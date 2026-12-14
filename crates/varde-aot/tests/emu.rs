// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The x86-64 emulator from `support/emu.rs`, plus the instruction tests.

#[path = "support/emu.rs"]
#[allow(dead_code)] // the spec driver uses a subset of this.
mod emu_engine;

#[allow(unused_imports)]
use emu_engine::*;

#[cfg(test)]
mod tests {
    use super::*;
    use varde_aot::x86_64::compile;
    use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
    use varde_wasm::instr::{LoadOp, MemArg, StoreOp};
    use varde_wasm::{FuncType, ValType};

    fn konst(v: i32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I32(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn num(op: u8, src: [u32; 2], dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(src[0]), Reg(src[1])],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn run_program(program: &Program, args: &[u64]) -> u64 {
        let code = compile(program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        let mut memory = vec![0u8; 1 << 16];
        run(&code, 0, args, &mut instance, &mut memory).expect("runs")
    }

    fn sum_host(instance: &mut [u64], _memory: &mut Vec<u8>, args: &[u64]) -> u64 {
        instance[7] += 1;
        args[0] + args[1]
    }

    #[test]
    fn a_host_function_is_called_through_the_table() {
        let (three, four, got) = (100u32, 101, 102);
        let insts = vec![
            konst(3, three),
            konst(4, four),
            Inst {
                op: Op::Call(0),
                src: vec![Reg(three), Reg(four)],
                dst: vec![Reg(got)],
                dst_ty: vec![ValType::I32],
            },
        ];
        // Function 0 is the import, so the body is function 1.
        let program = Program {
            functions: vec![function(1, vec![], vec![ValType::I32], insts, got)],
        };
        let code = compile(&program, 1).expect("encodes");
        const TABLE_AT: usize = 64;
        let mut memory = vec![0u8; 4096];
        memory[TABLE_AT..TABLE_AT + 8].copy_from_slice(&HOST_BASE.to_le_bytes());
        let mut instance = vec![0u64; varde_aot::runtime::HEADER + 1];
        instance[varde_aot::runtime::HOST_TABLE] = TABLE_AT as u64;
        let v =
            run_with_hosts(&code, 1, &[], &mut instance, &mut memory, &[sum_host]).expect("runs");
        assert_eq!(v, 7);
        assert_eq!(instance[7], 1);
    }

    fn i64c(v: i64, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I64(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I64],
        }
    }

    /// A conversion of register 100 into a float, compared with 102.
    fn float_case(op: u8, src: Inst, want: Inst) -> Vec<Inst> {
        vec![
            src,
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![ValType::F64],
            },
            want,
            fcmp(0x61, 101, 102, 103),
        ]
    }

    /// A truncation of register 100 into an integer, compared with 102.
    fn int_case(op: u8, src: Inst, want: Inst, wide: bool) -> Vec<Inst> {
        vec![
            src,
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![if wide { ValType::I64 } else { ValType::I32 }],
            },
            want,
            Inst {
                op: Op::Num(if wide { 0x51 } else { 0x46 }),
                src: vec![Reg(101), Reg(102)],
                dst: vec![Reg(103)],
                dst_ty: vec![ValType::I32],
            },
        ]
    }

    /// One conversion, whose check has to come out true.
    fn check(name: &str, insts: Vec<Inst>) {
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, 103)],
        };
        assert_eq!(run_program(&program, &[]), 1, "{name}");
    }

    #[test]
    fn integers_and_doubles_convert() {
        let cases = [
            (
                "convert_i32_s",
                float_case(0xB7, konst(-7, 100), f64c(-7.0, 102)),
            ),
            (
                "convert_i32_u",
                float_case(0xB8, konst(-1, 100), f64c(4294967295.0, 102)),
            ),
            (
                "convert_i64_s",
                float_case(0xB9, i64c(-9, 100), f64c(-9.0, 102)),
            ),
            (
                "convert_i64_u",
                float_case(0xBA, i64c(-1, 100), f64c(18446744073709551616.0, 102)),
            ),
            (
                "trunc_i32_s",
                int_case(0xAA, f64c(-3.9, 100), konst(-3, 102), false),
            ),
            // The open interval below the minimum still truncates to it.
            (
                "trunc_i32_s_below_the_minimum",
                int_case(0xAA, f64c(-2147483648.9, 100), konst(i32::MIN, 102), false),
            ),
            (
                "trunc_i32_u",
                int_case(0xAB, f64c(4.9, 100), konst(4, 102), false),
            ),
            (
                "trunc_i32_u_of_a_negative_fraction",
                int_case(0xAB, f64c(-0.5, 100), konst(0, 102), false),
            ),
            (
                "trunc_i64_s",
                int_case(
                    0xB0,
                    f64c(1099511627776.0, 100),
                    i64c(1099511627776, 102),
                    true,
                ),
            ),
            (
                "trunc_i64_u",
                int_case(0xB1, f64c(12345678901.0, 100), i64c(12345678901, 102), true),
            ),
            // At 2^63 the unsigned conversion has to flip the sign bit.
            (
                "trunc_i64_u_above_2_63",
                int_case(
                    0xB1,
                    f64c(9223372036854775808.0, 100),
                    i64c(i64::MIN, 102),
                    true,
                ),
            ),
            (
                "reinterpret_round_trip",
                vec![
                    i64c(0x4009_21FB_5444_2D18, 100),
                    Inst {
                        op: Op::Num(0xBF),
                        src: vec![Reg(100)],
                        dst: vec![Reg(101)],
                        dst_ty: vec![ValType::F64],
                    },
                    Inst {
                        op: Op::Num(0xBD),
                        src: vec![Reg(101)],
                        dst: vec![Reg(102)],
                        dst_ty: vec![ValType::I64],
                    },
                    i64c(0x4009_21FB_5444_2D18, 103),
                    Inst {
                        op: Op::Num(0x51),
                        src: vec![Reg(102), Reg(103)],
                        dst: vec![Reg(104)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
            ),
        ];
        for (name, insts) in cases {
            if name == "reinterpret_round_trip" {
                let program = Program {
                    functions: vec![function(0, vec![], vec![ValType::I32], insts, 104)],
                };
                assert_eq!(run_program(&program, &[]), 1, "{name}");
            } else {
                check(name, insts);
            }
        }
    }

    #[test]
    fn an_out_of_range_truncation_traps() {
        let cases: [(u8, f64, ValType); 7] = [
            (0xAA, f64::NAN, ValType::I32),
            (0xAA, 2147483648.0, ValType::I32),
            (0xAA, -2147483649.0, ValType::I32),
            (0xAB, -1.0, ValType::I32),
            (0xAB, 4294967296.0, ValType::I32),
            (0xB0, 9223372036854775808.0, ValType::I64),
            (0xB1, 18446744073709551616.0, ValType::I64),
        ];
        for (op, value, ty) in cases {
            let insts = vec![
                f64c(value, 100),
                Inst {
                    op: Op::Num(op),
                    src: vec![Reg(100)],
                    dst: vec![Reg(101)],
                    dst_ty: vec![ty],
                },
            ];
            let program = Program {
                functions: vec![function(0, vec![], vec![ty], insts, 101)],
            };
            let code = compile(&program, 0).expect("encodes");
            let mut instance = vec![0u64; varde_aot::runtime::HEADER];
            let mut memory = vec![0u8; 65536];
            let err = run(&code, 0, &[], &mut instance, &mut memory).expect_err("must trap");
            assert_eq!(err, "trap 4", "op {op:#x} of {value}");
        }
    }

    fn f32c(v: f32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::F32(v.to_bits())),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn f32op(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn f32one(op: u8, a: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn check_value(name: &str, insts: Vec<Inst>, ret: u32, want: u64) {
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, ret)],
        };
        assert_eq!(run_program(&program, &[]), want, "{name}");
    }

    #[test]
    fn single_precision_floats_run() {
        // (3.5 + 1.0) * 2.0 - 4.0 = 5.0, 5.0 / 5.0 = 1.0, and 7/3 compared with
        // what Rust rounds the same operation to.
        let mut insts = vec![
            f32c(3.5, 10),
            f32c(1.0, 11),
            f32op(0x92, 10, 11, 12), // add
            f32c(2.0, 13),
            f32op(0x94, 12, 13, 14), // mul
            f32c(4.0, 15),
            f32op(0x93, 14, 15, 16), // sub
            f32c(5.0, 17),
            f32op(0x95, 16, 17, 18), // div
            f32c(1.0, 19),
            fcmp(0x5B, 18, 19, 20),
            f32c(7.0, 21),
            f32c(3.0, 22),
            f32op(0x95, 21, 22, 23),
            f32c(7.0f32 / 3.0f32, 24),
            fcmp(0x5B, 23, 24, 25),
        ];
        insts.push(num(0x6A, [20, 25], 26));
        check_value("single_precision_floats_run", insts, 26, 2);
    }

    #[test]
    fn the_rounding_modes_round_to_integral_values() {
        // trunc(-2.75) = -2, floor(-2.75) = -3, ceil(2.25) = 3 and
        // nearest(2.5) = 2 (ties to even): four comparisons, all true.
        let insts = vec![
            f64c(-2.75, 10),
            fun(0x9D, 10, 11),
            f64c(-2.0, 12),
            fcmp(0x61, 11, 12, 13),
            fun(0x9C, 10, 14),
            f64c(-3.0, 15),
            fcmp(0x61, 14, 15, 16),
            f64c(2.25, 17),
            fun(0x9B, 17, 18),
            f64c(3.0, 19),
            fcmp(0x61, 18, 19, 20),
            f64c(2.5, 21),
            fun(0x9E, 21, 22),
            f64c(2.0, 23),
            fcmp(0x61, 22, 23, 24),
            num(0x6A, [13, 16], 25),
            num(0x6A, [20, 24], 26),
            num(0x6A, [25, 26], 27),
        ];
        check_value("the_rounding_modes_round_to_integral_values", insts, 27, 4);
    }

    /// The run programs, compiled for x86-64 and executed here, must log what
    /// the interpreter logs. The driver works, but the emulator is not yet
    /// complete enough for the whole corpus; `docs/STUBS.md` lists what the
    /// failures show.
    #[test]
    fn every_run_test_matches_the_interpreter_on_x86() {
        use std::cell::RefCell;
        use varde_wasm::ExternType;

        thread_local! {
            static LOG: RefCell<String> = const { RefCell::new(String::new()) };
            /// Where the call table starts: the heap may grow up to here.
            static HEAP_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        }

        // The two host functions a `fn main` program can reach: the log and the
        // grow hook. Their addresses are `HOST_BASE + index`.
        #[allow(clippy::ptr_arg)] // `HostFn` hands every host a `&mut Vec<u8>`.
        fn log_write(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
            let size = instance[1] as usize;
            if args[0] != 1 {
                instance[3] = 1;
                return 0;
            }
            let (at, len) = (args[1] as u32 as usize, args[2] as u32 as usize);
            if at.checked_add(len).is_none_or(|end| end > size) {
                instance[3] = 1;
                return 0;
            }
            match std::str::from_utf8(&memory[at..at + len]) {
                Ok(text) => LOG.with(|log| {
                    let mut log = log.borrow_mut();
                    log.push_str(text);
                    log.push('\n');
                }),
                Err(_) => instance[3] = 1,
            }
            0
        }

        fn grow(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
            let old = instance[1] / 65_536;
            if old + args[0] > 4096 || instance[1] + args[0] * 65_536 > HEAP_LIMIT.with(|l| l.get())
            {
                return u64::MAX;
            }
            instance[1] += args[0] * 65_536;
            memory.resize(memory.len().max(instance[1] as usize), 0);
            old
        }

        let hosts: Vec<HostFn> = vec![log_write, grow];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
        // Debug aid: `VARDE_RUN_ONE=strings.varde` runs a single program.
        let only = std::env::var("VARDE_RUN_ONE")
            .ok()
            .filter(|v| !v.is_empty());
        let mut ran = 0;
        let mut failures = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("tests/run exists") {
            let path = entry.expect("readable entry").path();
            if path.extension().is_none_or(|e| e != "varde") {
                continue;
            }
            ran += 1;
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            if let Some(one) = &only
                && &name != one
            {
                continue;
            }
            let src = std::fs::read_to_string(&path).expect("readable source");
            let wasm = match varde_cli::compile(&src) {
                Ok(wasm) => wasm,
                Err(errors) => {
                    failures.push(format!("{name}: compile failed: {errors:?}"));
                    continue;
                }
            };
            let expected = varde_host_mock::run(&wasm).map(|o| o.log);
            // Both ways of lowering: for any module, and for one that keeps
            // its memory typed (the Varde compiler's modules do).
            let got = run_module(&wasm, &hosts, false).and_then(|plain| {
                let typed = run_module(&wasm, &hosts, true)?;
                if typed == plain {
                    Ok(plain)
                } else {
                    Err(format!("typed lowering {typed:?}, plain {plain:?}"))
                }
            });
            match (&expected, &got) {
                (Ok(a), Ok(b)) if a == b => {}
                (Ok(a), Ok(b)) => {
                    failures.push(format!("{name}: interpreter {a:?}, x86 {b:?}"));
                }
                (_, Err(e)) => failures.push(format!("{name}: {e}")),
                (Err(e), Ok(_)) => failures.push(format!("{name}: interpreter failed: {e}")),
            }
        }
        if only.is_none() {
            assert!(ran >= 40, "found only {ran} run tests");
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));

        /// Compiles for x86-64 and runs `main` (and `varde_live`) here.
        fn run_module(wasm: &[u8], hosts: &[HostFn], typed: bool) -> Result<String, String> {
            let module = varde_wasm::decode(wasm).map_err(|e| format!("decode: {e}"))?;
            varde_wasm::validate(&module).map_err(|e| format!("validate: {e}"))?;
            let program = if typed {
                varde_aot::lower_x86_64_typed(&module)
            } else {
                varde_aot::lower_x86_64(&module)
            }
            .map_err(|e| e.to_string())?;
            let imports = module
                .imports
                .iter()
                .filter(|i| matches!(i.ty, ExternType::Func(_)))
                .count();
            let code = compile(&program, imports as u32).map_err(|e| e.to_string())?;
            let limits = module
                .memories
                .first()
                .copied()
                .unwrap_or(varde_wasm::Limits { min: 1, max: None });
            let pages = limits.min.max(1) as usize;
            // The indirect-call table, which the emulator reads through the
            // same linear memory, sits after room for the heap to grow into
            // (`memory.grow` stops at the table).
            const GROWTH: usize = 64;
            let mut memory = vec![0u8; (pages + GROWTH + 1) * 65_536];
            let table_at = ((pages + GROWTH) * 65_536) as u64;
            HEAP_LIMIT.with(|l| l.set(table_at));
            let mut layout = {
                let mut view = memory[..pages * 65_536].to_vec();
                let layout = varde_aot::runtime::layout(&module, &code.entries, 0, 1, 0, &mut view)
                    .map_err(|e| e.to_string())?;
                memory[..pages * 65_536].copy_from_slice(&view);
                layout
            };
            let mut host_table: Vec<u64> = Vec::new();
            for import in &module.imports {
                if let ExternType::Func(_) = import.ty {
                    if import.module == "tindr" && import.name == "log_write" {
                        host_table.push(HOST_BASE);
                    } else {
                        return Err(format!(
                            "import {}.{} is not in the mock",
                            import.module, import.name
                        ));
                    }
                }
            }
            let mut instance = std::mem::take(&mut layout.instance);
            let table = std::mem::take(&mut layout.table);
            // The call table lives inside the memory of this emulator.
            for (i, word) in table.iter().enumerate() {
                let at = table_at as usize + i * 8;
                memory[at..at + 8].copy_from_slice(&word.to_le_bytes());
            }
            // The layout put a host pointer there; this emulator reads the
            // table through its own memory instead.
            if instance[varde_aot::runtime::TABLE_LEN] > 0 {
                instance[varde_aot::runtime::TABLE_BASE] = table_at;
            }
            // The host table is a row of addresses, written into the extra page
            // right after the call table.
            let host_at = table_at as usize + table.len() * 8;
            for (i, _) in host_table.iter().enumerate() {
                let word = HOST_BASE + i as u64;
                memory[host_at + i * 8..host_at + i * 8 + 8].copy_from_slice(&word.to_le_bytes());
            }
            instance[varde_aot::runtime::HOST_TABLE] = host_at as u64;
            instance[varde_aot::runtime::GROW] = HOST_BASE + 1;

            let entry = module
                .exports
                .iter()
                .find(|e| e.name == "main" && matches!(e.kind, varde_wasm::ExternKind::Func))
                .ok_or("no 'main' export")?
                .index;
            LOG.with(|log| log.borrow_mut().clear());
            run_with_hosts(&code, entry, &[], &mut instance, &mut memory, hosts)
                .map_err(|e| format!("x86: {e}"))?;
            if let Some(live) = module
                .exports
                .iter()
                .find(|e| e.name == "varde_live" && matches!(e.kind, varde_wasm::ExternKind::Func))
            {
                let room =
                    run_with_hosts(&code, live.index, &[], &mut instance, &mut memory, hosts)
                        .map_err(|e| format!("x86: {e}"))?;
                if room as i32 != 0 {
                    return Err(format!("objects still alive after main: {}", room as i32));
                }
            }
            Ok(LOG.with(|log| log.borrow().clone()))
        }
    }

    #[test]
    fn sign_extensions_narrow_the_value() {
        // i32.extend8_s(0x1FF) and i32.extend16_s(0x1FFFF) are both -1.
        let insts = vec![
            konst(0x1FF, 10),
            Inst {
                op: Op::Num(0xC0),
                src: vec![Reg(10)],
                dst: vec![Reg(11)],
                dst_ty: vec![ValType::I32],
            },
            konst(0x1_FFFF, 12),
            Inst {
                op: Op::Num(0xC1),
                src: vec![Reg(12)],
                dst: vec![Reg(13)],
                dst_ty: vec![ValType::I32],
            },
            num(0x6A, [11, 13], 14),
        ];
        check_value("sign_extensions_narrow_the_value", insts, 14, 0xFFFF_FFFE);
    }

    #[test]
    fn demote_and_promote_round_trip() {
        // (1.5 + 2.25) as f32 and back is still 3.75.
        let insts = vec![
            f64c(1.5, 10),
            f64c(2.25, 11),
            fop(0xA0, 10, 11, 12),
            f32one(0xB6, 12, 13),
            Inst {
                op: Op::Num(0xBB),
                src: vec![Reg(13)],
                dst: vec![Reg(14)],
                dst_ty: vec![ValType::F64],
            },
            f64c(3.75, 15),
            fcmp(0x61, 14, 15, 16),
        ];
        check_value("demote_and_promote_round_trip", insts, 16, 1);
    }

    #[test]
    fn select_picks_a_float_by_condition() {
        // select(1.0, 2.0, 0) is 2.0.
        let insts = vec![
            f64c(1.0, 10),
            f64c(2.0, 11),
            konst(0, 12),
            Inst {
                op: Op::Select,
                src: vec![Reg(10), Reg(11), Reg(12)],
                dst: vec![Reg(13)],
                dst_ty: vec![ValType::F64],
            },
            f64c(2.0, 14),
            fcmp(0x61, 13, 14, 15),
        ];
        check_value("select_picks_a_float_by_condition", insts, 15, 1);
    }

    #[test]
    fn an_integer_branch_ignores_earlier_float_flags() {
        // `ucomisd` on two equal floats leaves ZF set. The `BrIf` after it
        // branches on an integer register, and its own compare must decide.
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![
                            f64c(1.0, 10),
                            f64c(1.0, 11),
                            fcmp(0x61, 10, 11, 12), // f64.eq
                        ],
                        term: Terminator::BrIf {
                            cond: Reg(0),
                            target: 1,
                            args: vec![],
                            other: 2,
                        },
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![konst(5, 13)],
                        term: Terminator::Return(vec![Reg(13)]),
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![konst(6, 13)],
                        term: Terminator::Return(vec![Reg(13)]),
                    },
                ],
            }],
        };
        assert_eq!(run_program(&program, &[1]), 5, "a nonzero condition");
        assert_eq!(run_program(&program, &[0]), 6, "a zero condition");
    }

    #[test]
    fn select_picks_an_int_by_condition() {
        // select(7, 9, 1) is 7 and select(7, 9, 0) is 9; 7 + 9 == 16.
        let select = |cond, dst| Inst {
            op: Op::Select,
            src: vec![Reg(10), Reg(11), Reg(cond)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        };
        let insts = vec![
            konst(7, 10),
            konst(9, 11),
            konst(1, 12),
            select(12, 13),
            konst(0, 14),
            select(14, 15),
            konst(16, 16),
            num(0x6A, [13, 15], 17),
            num(0x46, [17, 16], 18),
        ];
        check_value("select_picks_an_int_by_condition", insts, 18, 1);
    }

    #[test]
    fn single_precision_unary_min_max_and_copysign() {
        // 2.5 + (-2.5) + 2 + 3 + 2 = 7, then copysign(7, -2) = -7.
        let mut insts = vec![
            f32c(-2.5, 10),
            f32one(0x8B, 10, 11), // abs
            f32c(2.5, 12),
            f32one(0x8C, 12, 13), // neg
            f32op(0x92, 11, 13, 14),
            f32c(3.0, 15),
            f32c(2.0, 16),
            f32op(0x96, 15, 16, 17), // min
            f32op(0x97, 15, 16, 18), // max
            f32op(0x92, 17, 18, 19),
            f32c(4.0, 20),
            f32one(0x91, 20, 21), // sqrt
            f32op(0x92, 14, 19, 22),
            f32op(0x92, 22, 21, 23),
            f32c(-2.0, 24),
            f32op(0x98, 23, 24, 25), // copysign
            f32c(-7.0, 26),
            fcmp(0x5B, 25, 26, 27),
        ];
        insts.push(f64c(-3.5, 30));
        insts.push(f64c(2.0, 31));
        insts.push(fop(0xA6, 30, 31, 32));
        insts.push(f64c(3.5, 33));
        insts.push(fcmp(0x61, 32, 33, 34));
        insts.push(num(0x6A, [27, 34], 35));
        check_value("single_precision_unary_min_max_and_copysign", insts, 35, 2);
    }

    #[test]
    fn single_precision_floats_travel_through_memory() {
        let mut insts = vec![
            konst(0, 10),
            f32c(2.5, 11),
            Inst {
                op: Op::Store(
                    StoreOp::F32,
                    MemArg {
                        align: 0,
                        offset: 4,
                    },
                ),
                src: vec![Reg(10), Reg(11)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            Inst {
                op: Op::Load(
                    LoadOp::F32,
                    MemArg {
                        align: 0,
                        offset: 4,
                    },
                ),
                src: vec![Reg(10)],
                dst: vec![Reg(12)],
                dst_ty: vec![ValType::F32],
            },
            f32c(2.5, 13),
            fcmp(0x5B, 12, 13, 14),
            f32op(0x92, 12, 12, 15),
            f32c(5.0, 16),
            fcmp(0x5B, 15, 16, 17),
        ];
        insts.push(num(0x6A, [14, 17], 18));
        check_value(
            "single_precision_floats_travel_through_memory",
            insts,
            18,
            2,
        );
    }

    fn grow_host(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
        let old = instance[1] >> 16;
        let new = (old + args[0]) * 65536;
        memory.resize(new as usize, 0);
        instance[1] = new;
        old
    }

    #[test]
    fn memory_grow_calls_the_grow_hook() {
        let (delta, old, size, ten, scaled, total) = (100u32, 101, 102, 103, 104, 105);
        let insts = vec![
            konst(2, delta),
            Inst {
                op: Op::MemoryGrow,
                src: vec![Reg(delta)],
                dst: vec![Reg(old)],
                dst_ty: vec![ValType::I32],
            },
            Inst {
                op: Op::MemorySize,
                src: Vec::new(),
                dst: vec![Reg(size)],
                dst_ty: vec![ValType::I32],
            },
            konst(10, ten),
            num(0x6C, [old, ten], scaled),
            num(0x6A, [scaled, size], total),
        ];
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, total)],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut memory = vec![0u8; 65536];
        let mut instance = vec![0u64; varde_aot::runtime::HEADER];
        instance[varde_aot::runtime::GROW] = HOST_BASE;
        let v =
            run_with_hosts(&code, 0, &[], &mut instance, &mut memory, &[grow_host]).expect("runs");
        // One page before the grow, three after: 1 * 10 + 3.
        assert_eq!(v, 13);
        assert_eq!(instance[varde_aot::runtime::MEMORY_SIZE], 3 * 65536);
    }

    #[test]
    fn a_grow_without_a_hook_fails() {
        let (delta, got) = (100u32, 101);
        let insts = vec![
            konst(1, delta),
            Inst {
                op: Op::MemoryGrow,
                src: vec![Reg(delta)],
                dst: vec![Reg(got)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, got)],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut memory = vec![0u8; 65536];
        let mut instance = vec![0u64; varde_aot::runtime::HEADER];
        let v = run(&code, 0, &[], &mut instance, &mut memory).expect("runs");
        assert_eq!(v, 0xFFFF_FFFF);
    }

    fn f64c(v: f64, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::F64(v.to_bits())),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    fn fop(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    fn fun(op: u8, a: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    /// An f64 comparison leaves an i32.
    fn fcmp(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    /// `op(a, b) == want`, as an i32 the caller can add up.
    fn pair(insts: &mut Vec<Inst>, next: &mut u32, op: u8, a: f64, b: f64, want: f64) -> u32 {
        let ra = *next;
        let rb = *next + 1;
        let rd = *next + 2;
        let re = *next + 3;
        let rq = *next + 4;
        *next += 5;
        insts.push(f64c(a, ra));
        insts.push(f64c(b, rb));
        insts.push(fop(op, ra, rb, rd));
        insts.push(f64c(want, re));
        insts.push(fcmp(0x61, rd, re, rq));
        rq
    }

    /// `op(a) == want`, as an i32.
    fn single(insts: &mut Vec<Inst>, next: &mut u32, op: u8, a: f64, want: f64) -> u32 {
        let ra = *next;
        let rd = *next + 1;
        let re = *next + 2;
        let rq = *next + 3;
        *next += 4;
        insts.push(f64c(a, ra));
        insts.push(fun(op, ra, rd));
        insts.push(f64c(want, re));
        insts.push(fcmp(0x61, rd, re, rq));
        rq
    }

    /// One function whose entry block returns `ret`.
    fn function(
        index: u32,
        params: Vec<ValType>,
        results: Vec<ValType>,
        insts: Vec<Inst>,
        ret: u32,
    ) -> Function {
        let base: Vec<Reg> = (0..params.len() as u32).map(Reg).collect();
        Function {
            index,
            ty: FuncType {
                params: params.clone(),
                results,
            },
            entry: 0,
            blocks: vec![Block {
                params: base,
                param_types: params,
                insts,
                term: Terminator::Return(vec![Reg(ret)]),
            }],
        }
    }

    #[test]
    fn floating_point_arithmetic_and_comparisons() {
        let binary = [
            ("add", 0xA0, 1.5, 2.25, 3.75),
            ("sub", 0xA1, 1.0, 0.25, 0.75),
            ("mul", 0xA2, 2.0, 3.5, 7.0),
            ("div", 0xA3, 1.0, 4.0, 0.25),
            ("min", 0xA4, 3.0, 2.0, 2.0),
            ("max", 0xA5, 3.0, 2.0, 3.0),
        ];
        for (name, op, a, b, want) in binary {
            let mut insts = Vec::new();
            let mut next = 100u32;
            let check = pair(&mut insts, &mut next, op, a, b, want);
            check_one(name, insts, check);
        }
        let unary = [
            ("abs", 0x99, -3.5, 3.5),
            ("neg", 0x9A, 2.5, -2.5),
            ("sqrt", 0x9F, 9.0, 3.0),
        ];
        for (name, op, a, want) in unary {
            let mut insts = Vec::new();
            let mut next = 100u32;
            let check = single(&mut insts, &mut next, op, a, want);
            check_one(name, insts, check);
        }
    }

    /// Runs one function that returns `check` and demands a true result.
    fn check_one(name: &str, insts: Vec<Inst>, check: u32) {
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, check)],
        };
        assert_eq!(run_program(&program, &[]), 1, "{name}");
    }

    #[test]
    fn an_unordered_comparison_is_false() {
        let mut insts = Vec::new();
        let mut next = 100u32;
        let nanr = next;
        let oner = next + 1;
        next += 2;
        insts.push(f64c(f64::NAN, nanr));
        insts.push(f64c(1.0, oner));
        let mut checks = Vec::new();
        for op in [0x63u8, 0x65, 0x64] {
            let c = next;
            next += 1;
            insts.push(fcmp(op, nanr, oner, c));
            checks.push(c);
        }
        // The three are false, so they leave the count at three.
        let acc = next;
        next += 1;
        insts.push(konst(3, acc));
        insts.push(num(0x6B, [acc, checks[0]], next));
        let mut acc = next;
        next += 1;
        for c in &checks[1..] {
            let d = next;
            next += 1;
            insts.push(num(0x6B, [acc, *c], d));
            acc = d;
        }
        // `ne` is true for a NaN.
        let ne = next;
        next += 1;
        insts.push(fcmp(0x62, nanr, nanr, ne));
        let total = next;
        insts.push(num(0x6A, [acc, ne], total));
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, total)],
        };
        assert_eq!(run_program(&program, &[]), 4);
    }

    #[test]
    fn floats_travel_through_memory_and_calls() {
        let mut insts = Vec::new();
        let mut next = 100u32;
        let addr = next;
        let v = next + 1;
        let back = next + 2;
        let want = next + 3;
        let q1 = next + 4;
        next += 5;
        insts.push(konst(0, addr));
        insts.push(f64c(2.5, v));
        insts.push(Inst {
            op: Op::Store(
                StoreOp::F64,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr), Reg(v)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(Inst {
            op: Op::Load(
                LoadOp::F64,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr)],
            dst: vec![Reg(back)],
            dst_ty: vec![ValType::F64],
        });
        insts.push(f64c(2.5, want));
        insts.push(fcmp(0x61, back, want, q1));
        let got = next;
        let two = next + 1;
        let q2 = next + 2;
        next += 3;
        insts.push(Inst {
            op: Op::Call(1),
            src: Vec::new(),
            dst: vec![Reg(got)],
            dst_ty: vec![ValType::F64],
        });
        insts.push(f64c(6.25, two));
        insts.push(fcmp(0x61, got, two, q2));
        let both = next;
        insts.push(num(0x6A, [q1, q2], both));
        // The callee returns an f64, and a float parameter arrives as bits.
        let program = Program {
            functions: vec![
                function(0, vec![], vec![ValType::I32], insts, both),
                function(
                    1,
                    vec![ValType::F64],
                    vec![ValType::F64],
                    vec![f64c(6.25, 0)],
                    0,
                ),
                function(
                    2,
                    vec![ValType::F64],
                    vec![ValType::I32],
                    vec![f64c(1.5, 1), fcmp(0x61, 0, 1, 2)],
                    2,
                ),
            ],
        };
        let mut memory = vec![0u8; 4096];
        assert_eq!(run_memory(&program, &mut memory).expect("runs"), 2);
    }

    #[test]
    fn computes_42() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![konst(40, 0), konst(2, 1), num(0x6A, [0, 1], 2)],
                    term: Terminator::Return(vec![Reg(2)]),
                }],
            }],
        };
        assert_eq!(run_program(&program, &[]), 42);
    }

    #[test]
    fn passes_arguments_and_multiplies() {
        // f(a, b) = a * 3 + b
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32, ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![Reg(0), Reg(1)],
                    param_types: vec![ValType::I32, ValType::I32],
                    insts: vec![konst(3, 2), num(0x6C, [0, 2], 3), num(0x6A, [3, 1], 4)],
                    term: Terminator::Return(vec![Reg(4)]),
                }],
            }],
        };
        assert_eq!(run_program(&program, &[4, 5]), 17);
    }

    #[test]
    fn branches_to_the_larger_value() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32, ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![Reg(0), Reg(1)],
                        param_types: vec![ValType::I32, ValType::I32],
                        insts: vec![num(0x48, [0, 1], 2)],
                        term: Terminator::BrIf {
                            cond: Reg(2),
                            target: 1,
                            args: Vec::new(),
                            other: 2,
                        },
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![],
                        term: Terminator::Return(vec![Reg(1)]),
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![],
                        term: Terminator::Return(vec![Reg(0)]),
                    },
                ],
            }],
        };
        {
            let code = compile(&program, 0).expect("encodes");
            eprintln!("TEXT {:02X?}", code.text);
            let mut inst = [0u64; 64];
            let v = run(&code, 0, &[3, 9], &mut inst, &mut vec![0u8; 4096]).unwrap();
            eprintln!("RESULT {v}");
            assert_eq!(v, 9);
        }
        assert_eq!(run_program(&program, &[9, 3]), 9);
        assert_eq!(run_program(&program, &[7, 7]), 7);
    }

    #[test]
    fn calls_another_function() {
        // f0(a) = f1(a) + 1, f1(x) = x * 2
        let program = Program {
            functions: vec![
                Function {
                    index: 0,
                    ty: FuncType {
                        params: vec![ValType::I32],
                        results: vec![ValType::I32],
                    },
                    entry: 0,
                    blocks: vec![Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![
                            Inst {
                                op: Op::Call(1),
                                src: vec![Reg(0)],
                                dst: vec![Reg(1)],
                                dst_ty: vec![ValType::I32],
                            },
                            konst(1, 2),
                            num(0x6A, [1, 2], 3),
                        ],
                        term: Terminator::Return(vec![Reg(3)]),
                    }],
                },
                Function {
                    index: 1,
                    ty: FuncType {
                        params: vec![ValType::I32],
                        results: vec![ValType::I32],
                    },
                    entry: 0,
                    blocks: vec![Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![konst(2, 1), num(0x6C, [0, 1], 2)],
                        term: Terminator::Return(vec![Reg(2)]),
                    }],
                },
            ],
        };
        assert_eq!(run_program(&program, &[5]), 11);
    }

    #[test]
    fn spilled_values_survive() {
        // Twelve values that are all live at once: more than the nine integer
        // registers, so some of them live in the frame.
        let mut insts: Vec<Inst> = (0..12).map(|i| konst(i, i as u32)).collect();
        let mut acc = 0u32;
        for i in 1..12u32 {
            let dst = 12 + i;
            insts.push(num(0x6A, [acc, i], dst));
            acc = dst;
        }
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts,
                    term: Terminator::Return(vec![Reg(acc)]),
                }],
            }],
        };
        assert_eq!(run_program(&program, &[]), 66);
    }

    #[test]
    fn globals_live_in_the_instance() {
        // g0 = 5; g1 = g0 + 1; return g1
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![
                        konst(5, 0),
                        Inst {
                            op: Op::GlobalSet(0),
                            src: vec![Reg(0)],
                            dst: Vec::new(),
                            dst_ty: Vec::new(),
                        },
                        Inst {
                            op: Op::GlobalGet(0),
                            src: Vec::new(),
                            dst: vec![Reg(1)],
                            dst_ty: vec![ValType::I32],
                        },
                        konst(1, 2),
                        num(0x6A, [1, 2], 3),
                        Inst {
                            op: Op::GlobalSet(1),
                            src: vec![Reg(3)],
                            dst: Vec::new(),
                            dst_ty: Vec::new(),
                        },
                        Inst {
                            op: Op::GlobalGet(1),
                            src: Vec::new(),
                            dst: vec![Reg(4)],
                            dst_ty: vec![ValType::I32],
                        },
                    ],
                    term: Terminator::Return(vec![Reg(4)]),
                }],
            }],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        let mut memory = vec![0u8; 1 << 16];
        let v = run(&code, 0, &[], &mut instance, &mut memory).expect("runs");
        assert_eq!(v, 6);
        // Word 0 is the memory base, word 1 its size, word 2 the stack limit,
        // word 3 the trap code, words 4-5 the call table, word 6 the host
        // table, word 7 the grow hook and globals from 8.
        assert_eq!(instance[8], 5);
        assert_eq!(instance[9], 6);
    }

    fn one_block(insts: Vec<Inst>, result: u32) -> Program {
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts,
                    term: Terminator::Return(vec![Reg(result)]),
                }],
            }],
        }
    }

    fn address_inst(addr: u32, dst: u32) -> Inst {
        konst(addr as i32, dst)
    }

    fn store_at(op: StoreOp, value_reg: u32, addr_reg: u32) -> Inst {
        Inst {
            op: Op::Store(
                op,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr_reg), Reg(value_reg)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        }
    }

    fn load_at(op: LoadOp, addr_reg: u32, dst: u32, ty: ValType) -> Inst {
        Inst {
            op: Op::Load(
                op,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr_reg)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ty],
        }
    }

    fn run_memory(program: &Program, memory: &mut [u8]) -> Result<u64, String> {
        let code = compile(program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        run(&code, 0, &[], &mut instance, memory)
    }

    #[test]
    fn loads_and_stores_every_width() {
        let rows: Vec<(StoreOp, LoadOp, Const, ValType, u64)> = vec![
            (
                StoreOp::I32,
                LoadOp::I32,
                Const::I32(0x11223344),
                ValType::I32,
                0x11223344,
            ),
            (
                StoreOp::I32_8,
                LoadOp::I32S8,
                Const::I32(0xFF),
                ValType::I32,
                0xFFFF_FFFF,
            ),
            (
                StoreOp::I32_8,
                LoadOp::I32U8,
                Const::I32(0xFF),
                ValType::I32,
                0xFF,
            ),
            (
                StoreOp::I32_16,
                LoadOp::I32S16,
                Const::I32(0x8001),
                ValType::I32,
                0xFFFF_8001,
            ),
            (
                StoreOp::I32_16,
                LoadOp::I32U16,
                Const::I32(0x8001),
                ValType::I32,
                0x8001,
            ),
            (
                StoreOp::I64,
                LoadOp::I64,
                Const::I64(0x1122334455667788),
                ValType::I64,
                0x1122334455667788,
            ),
            (
                StoreOp::I64_8,
                LoadOp::I64S8,
                Const::I64(0x80),
                ValType::I64,
                0xFFFF_FFFF_FFFF_FF80,
            ),
            (
                StoreOp::I64_16,
                LoadOp::I64U16,
                Const::I64(0xBEEF),
                ValType::I64,
                0xBEEF,
            ),
            (
                StoreOp::I64_32,
                LoadOp::I64U32,
                Const::I64(0x1122334455667788),
                ValType::I64,
                0x55667788,
            ),
        ];
        for (store, load, value, ty, expected) in rows {
            let mut insts = vec![address_inst(0, 1)];
            let vreg = 2;
            insts.push(Inst {
                op: Op::Const(value),
                src: Vec::new(),
                dst: vec![Reg(vreg)],
                dst_ty: vec![ty],
            });
            insts.push(store_at(store, vreg, 1));
            insts.push(load_at(load, 1, 3, ty));
            let program = one_block(insts, 3);
            let mut memory = vec![0u8; 4096];
            let got = run_memory(&program, &mut memory).expect("runs");
            assert_eq!(got, expected, "{store:?} then {load:?}");
        }
    }

    #[test]
    fn sign_extension_on_load_from_a_known_memory() {
        let mut insts = vec![address_inst(0, 1)];
        insts.push(load_at(LoadOp::I64S32, 1, 2, ValType::I64));
        let program = one_program_result(insts, 2);
        let mut memory = vec![0u8; 4096];
        memory[..4].copy_from_slice(&0x8899AABBu32.to_le_bytes());
        let got = run_memory(&program, &mut memory).expect("runs");
        assert_eq!(got, 0xFFFF_FFFF_8899_AABB);
    }

    fn one_program_result(insts: Vec<Inst>, result: u32) -> Program {
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I64],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts,
                    term: Terminator::Return(vec![Reg(result)]),
                }],
            }],
        }
    }

    #[test]
    fn out_of_bounds_traps() {
        // Read the last two bytes as an i32: the check has to fire.
        let insts = vec![
            address_inst(4094, 1),
            load_at(LoadOp::I32, 1, 2, ValType::I32),
        ];
        let program = one_block(insts, 2);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");

        // And a store past the end.
        let mut insts = vec![address_inst(4096, 1)];
        insts.push(Inst {
            op: Op::Const(Const::I32(1)),
            src: Vec::new(),
            dst: vec![Reg(2)],
            dst_ty: vec![ValType::I32],
        });
        insts.push(store_at(StoreOp::I32, 2, 1));
        insts.push(address_inst(0, 3));
        let program = one_block(insts, 3);
        assert!(run_memory(&program, &mut memory).is_err());
    }

    fn load_with_offset(addr_reg: u32, offset: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Load(LoadOp::I32, MemArg { align: 0, offset }),
            src: vec![Reg(addr_reg)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn block(insts: Vec<Inst>, term: Terminator) -> Block {
        Block {
            params: vec![],
            param_types: vec![],
            insts,
            term,
        }
    }

    fn blocks_program(blocks: Vec<Block>) -> Program {
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks,
            }],
        }
    }

    // An earlier bounds check only covers the bytes it checked (D149): a later
    // access through the same register with a larger offset is still checked.
    #[test]
    fn a_passed_bounds_check_does_not_cover_a_larger_offset() {
        let insts = vec![
            address_inst(4000, 1),
            load_with_offset(1, 0, 2),
            load_with_offset(1, 92, 3),
            load_with_offset(1, 100, 4),
        ];
        let program = one_block(insts, 4);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        // The same without the last access: the smaller offsets are inside.
        let insts = vec![
            address_inst(4000, 1),
            load_with_offset(1, 92, 2),
            load_with_offset(1, 0, 3),
            load_with_offset(1, 88, 4),
        ];
        let program = one_block(insts, 4);
        assert_eq!(run_memory(&program, &mut memory), Ok(0));
    }

    // One check may cover the later accesses of a run of loads (the largest
    // extent first), but never reach past a store: a trap that comes after a
    // store must leave the store done, as WebAssembly says.
    #[test]
    fn a_hoisted_bounds_check_stops_at_a_store() {
        let build = |store_first: bool| {
            let mut insts = vec![address_inst(4000, 1), konst(7, 5)];
            if store_first {
                insts.push(store_at(StoreOp::I32, 5, 1));
            } else {
                insts.push(load_with_offset(1, 0, 6));
            }
            insts.push(load_with_offset(1, 100, 2));
            one_block(insts, 2)
        };
        // The store is the first access: it happens, then the load traps.
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&build(true), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        assert_eq!(
            &memory[4000..4004],
            &7u32.to_le_bytes(),
            "the store was done"
        );
        // Two loads: the first check already reaches the second, same trap.
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&build(false), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        // A store in the middle of the run is the last access the check covers.
        let program = one_block(
            vec![
                address_inst(4000, 1),
                konst(9, 5),
                load_with_offset(1, 0, 6),
                store_at(StoreOp::I32, 5, 1),
                load_with_offset(1, 100, 2),
            ],
            2,
        );
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        assert_eq!(
            &memory[4000..4004],
            &9u32.to_le_bytes(),
            "the store was done"
        );
    }

    // The first trap in program order is the one reported: a division by zero
    // between two loads is not overtaken by the bounds check the later load
    // would have raised.
    #[test]
    fn a_hoisted_bounds_check_does_not_overtake_another_trap() {
        let program = one_block(
            vec![
                address_inst(4000, 1),
                konst(1, 5),
                konst(0, 6),
                load_with_offset(1, 0, 7),
                num(0x6D, [5, 6], 8),
                load_with_offset(1, 100, 2),
            ],
            2,
        );
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 3"), "the division traps first: {err}");
    }

    // The run of accesses the one check covers ends where the register gets a
    // new value, also when the first access itself writes it.
    #[test]
    fn a_hoisted_bounds_check_stops_at_a_load_that_overwrites_its_address() {
        // r1 = 4000; r1 = [r1] (which is 8); r2 = [r1 + 100]: valid, 108 < 4096.
        let load_into_self = Inst {
            op: Op::Load(
                LoadOp::I32,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(1)],
            dst: vec![Reg(1)],
            dst_ty: vec![ValType::I32],
        };
        let program = one_block(
            vec![
                address_inst(4000, 1),
                load_into_self,
                load_with_offset(1, 100, 2),
            ],
            2,
        );
        let mut memory = vec![0u8; 4096];
        memory[4000..4004].copy_from_slice(&8u32.to_le_bytes());
        memory[108..112].copy_from_slice(&5u32.to_le_bytes());
        assert_eq!(run_memory(&program, &mut memory), Ok(5));
    }

    // A store through another register comes between two loads: the later
    // load's trap must come after the store.
    #[test]
    fn a_hoisted_bounds_check_stops_at_a_store_through_another_register() {
        let program = one_block(
            vec![
                address_inst(4000, 1),
                address_inst(16, 3),
                konst(7, 5),
                load_with_offset(1, 0, 6),
                store_at(StoreOp::I32, 5, 3),
                load_with_offset(1, 100, 2),
            ],
            2,
        );
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        assert_eq!(&memory[16..20], &7u32.to_le_bytes(), "the store was done");
    }

    // A call comes between two loads: its effects happen before the later trap.
    #[test]
    fn a_hoisted_bounds_check_stops_at_a_call() {
        let insts = vec![
            address_inst(4000, 1),
            konst(3, 100),
            konst(4, 101),
            load_with_offset(1, 0, 6),
            Inst {
                op: Op::Call(0),
                src: vec![Reg(100), Reg(101)],
                dst: vec![Reg(102)],
                dst_ty: vec![ValType::I32],
            },
            load_with_offset(1, 100, 2),
        ];
        let program = Program {
            functions: vec![function(1, vec![], vec![ValType::I32], insts, 2)],
        };
        let code = compile(&program, 1).expect("encodes");
        let mut memory = vec![0u8; 4096];
        memory[64..72].copy_from_slice(&HOST_BASE.to_le_bytes());
        let mut instance = vec![0u64; varde_aot::runtime::HEADER + 1];
        instance[varde_aot::runtime::HOST_TABLE] = 64;
        let err = run_with_hosts(&code, 1, &[], &mut instance, &mut memory, &[sum_host])
            .expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        assert_eq!(instance[7], 1, "the host function ran before the trap");
    }

    // A block parameter is a new value: the checks passed for the register
    // before the block do not carry over to it (one way in, from b0).
    #[test]
    fn a_block_parameter_does_not_inherit_the_checks_of_its_register() {
        let program = blocks_program(vec![
            Block {
                params: vec![],
                param_types: vec![],
                insts: vec![
                    address_inst(0, 1),
                    load_with_offset(1, 0, 3),
                    address_inst(4094, 2),
                ],
                term: Terminator::Br {
                    target: 1,
                    args: vec![Reg(2)],
                },
            },
            Block {
                params: vec![Reg(1)],
                param_types: vec![ValType::I32],
                insts: vec![load_with_offset(1, 0, 4)],
                term: Terminator::Return(vec![Reg(4)]),
            },
        ]);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }

    // A register that is defined again has not passed any check.
    #[test]
    fn a_redefined_register_is_checked_again() {
        let insts = vec![
            address_inst(0, 1),
            load_with_offset(1, 0, 2),
            address_inst(4094, 1),
            load_with_offset(1, 0, 3),
        ];
        let program = one_block(insts, 3);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        // A load that defines its own address register: the next access
        // through the register uses the new value.
        let insts = vec![
            address_inst(0, 1),
            Inst {
                op: Op::Const(Const::I32(4094)),
                src: Vec::new(),
                dst: vec![Reg(5)],
                dst_ty: vec![ValType::I32],
            },
            store_at(StoreOp::I32, 5, 1),
            load_with_offset(1, 0, 1),
            load_with_offset(1, 0, 3),
        ];
        let program = one_block(insts, 3);
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }

    // The checks passed on one path into a block say nothing when the block
    // has two ways in; with one way in they carry over.
    #[test]
    fn bounds_checks_carry_over_one_edge_but_not_a_merge() {
        // b0 -(cond)-> b1: r1 = 4094, no access    \
        //    `-------> b2: r1 = 0, a checked load   -> b3: load [r1]
        let build = |cond: i32| {
            blocks_program(vec![
                block(
                    vec![konst(cond, 9)],
                    Terminator::BrIf {
                        cond: Reg(9),
                        target: 1,
                        args: vec![],
                        other: 2,
                    },
                ),
                block(
                    vec![address_inst(4094, 1)],
                    Terminator::Br {
                        target: 3,
                        args: vec![],
                    },
                ),
                block(
                    vec![address_inst(0, 1), load_with_offset(1, 0, 2)],
                    Terminator::Br {
                        target: 3,
                        args: vec![],
                    },
                ),
                block(
                    vec![load_with_offset(1, 0, 3)],
                    Terminator::Return(vec![Reg(3)]),
                ),
            ])
        };
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&build(1), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
        assert_eq!(run_memory(&build(0), &mut memory), Ok(0));
        // One way in: b1 redefines r1 after b0's checked access, b1 -> b2.
        let chain = blocks_program(vec![
            block(
                vec![address_inst(0, 1), load_with_offset(1, 0, 2)],
                Terminator::Fall(1),
            ),
            block(
                vec![address_inst(4094, 1), load_with_offset(1, 0, 3)],
                Terminator::Return(vec![Reg(3)]),
            ),
        ]);
        let err = run_memory(&chain, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }

    #[test]
    fn memory_fill_and_copy_stay_inside() {
        // fill 0..16 with 'A', copy it to 32, then read byte 47.
        let mut insts = vec![
            address_inst(0, 1),
            Inst {
                op: Op::Const(Const::I32(0x41)),
                src: Vec::new(),
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
            Inst {
                op: Op::Const(Const::I32(16)),
                src: Vec::new(),
                dst: vec![Reg(3)],
                dst_ty: vec![ValType::I32],
            },
            Inst {
                op: Op::MemoryFill,
                src: vec![Reg(1), Reg(2), Reg(3)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            address_inst(32, 4),
            address_inst(0, 5),
            address_inst(16, 5),
            Inst {
                op: Op::Const(Const::I32(16)),
                src: Vec::new(),
                dst: vec![Reg(6)],
                dst_ty: vec![ValType::I32],
            },
            address_inst(16, 6),
        ];
        // memory.copy dst=4, src=5, len=6 -- use fresh registers for clarity.
        insts.retain(|i| i.dst.first() != Some(&Reg(5)));
        insts.push(address_inst(0, 5));
        insts.push(Inst {
            op: Op::MemoryCopy,
            src: vec![Reg(4), Reg(5), Reg(6)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(address_inst(47, 7));
        insts.push(load_at(LoadOp::I32U8, 7, 8, ValType::I32));
        let program = one_block(insts, 8);
        let mut memory = vec![0u8; 4096];
        let got = run_memory(&program, &mut memory).expect("runs");
        assert_eq!(got, 0x41);
    }

    #[test]
    fn memory_size_and_grow() {
        // memory.size with 65536 bytes of memory is one page.
        let size = one_block(
            vec![Inst {
                op: Op::MemorySize,
                src: Vec::new(),
                dst: vec![Reg(0)],
                dst_ty: vec![ValType::I32],
            }],
            0,
        );
        let mut memory = vec![0u8; 65536];
        assert_eq!(run_memory(&size, &mut memory).expect("runs"), 1);

        // There is no allocator until the runtime arrives, so grow fails with
        // -1, which the specification allows.
        let grow = one_block(
            vec![
                konst(1, 0),
                Inst {
                    op: Op::MemoryGrow,
                    src: vec![Reg(0)],
                    dst: vec![Reg(1)],
                    dst_ty: vec![ValType::I32],
                },
            ],
            1,
        );
        assert_eq!(run_memory(&grow, &mut memory).expect("runs"), 0xFFFF_FFFF);
    }

    #[test]
    fn bounds_check_uses_the_offset_not_the_base() {
        // At run time the instance's word 0 is a real pointer, so a check that
        // compares the absolute address to the size traps on every access.
        let insts = vec![
            address_inst(0, 1),
            Inst {
                op: Op::Const(Const::I32(7)),
                src: Vec::new(),
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
            store_at(StoreOp::I32, 2, 1),
            load_at(LoadOp::I32, 1, 3, ValType::I32),
        ];
        let program = one_block(insts, 3);
        let code = compile(&program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        instance[0] = 1024;
        let mut memory = vec![0u8; 8192];
        let got = run(&code, 0, &[], &mut instance, &mut memory).expect("runs");
        assert_eq!(got, 7);
        assert_eq!(&memory[1024..1028], &7i32.to_le_bytes());

        // One byte past the end still traps with a non-zero base.
        let insts = vec![
            address_inst(8189, 1),
            Inst {
                op: Op::Const(Const::I32(7)),
                src: Vec::new(),
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
            store_at(StoreOp::I32, 2, 1),
            address_inst(0, 3),
        ];
        let program = one_block(insts, 3);
        let code = compile(&program, 0).expect("encodes");
        let err = run(&code, 0, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }
    #[test]
    fn division_traps_instead_of_faulting() {
        let div =
            |a: i32, b: i32| one_block(vec![konst(a, 0), konst(b, 1), num(0x6D, [0, 1], 2)], 2);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&div(7, 0), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 3"), "{err}");
        let err = run_memory(&div(i32::MIN, -1), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 4"), "{err}");
        assert_eq!(run_memory(&div(7, 2), &mut memory).expect("runs"), 3);
    }

    #[test]
    fn unreachable_traps_with_its_own_code() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![],
                    term: Terminator::Unreachable,
                }],
            }],
        };
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 2"), "{err}");
    }

    #[test]
    fn runaway_recursion_stops_at_the_stack_limit() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![Inst {
                        op: Op::Call(0),
                        src: vec![],
                        dst: vec![],
                        dst_ty: vec![],
                    }],
                    term: Terminator::Return(vec![]),
                }],
            }],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        // Word 2 is the lowest stack address the generated code may use.
        instance[2] = (STACK - 8192) as u64;
        let mut memory = vec![0u8; 4096];
        let err = run(&code, 0, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 5"), "{err}");
    }

    #[test]
    fn memory_copy_checks_both_ranges() {
        // Copy 16 bytes from 4090: the source runs past the end.
        let insts = vec![
            konst(0, 0),
            konst(4090, 1),
            konst(16, 2),
            Inst {
                op: Op::MemoryCopy,
                src: vec![Reg(0), Reg(1), Reg(2)],
                dst: vec![],
                dst_ty: vec![],
            },
        ];
        let program = one_block(insts, 0);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }
    /// Runs `memory.copy dst, src, len` on memory that holds `i % 251` at `i`.
    fn copy_in_memory(dst: i32, src: i32, len: i32) -> Vec<u8> {
        let insts = vec![
            konst(dst, 0),
            konst(src, 1),
            konst(len, 2),
            Inst {
                op: Op::MemoryCopy,
                src: vec![Reg(0), Reg(1), Reg(2)],
                dst: vec![],
                dst_ty: vec![],
            },
        ];
        let program = one_block(insts, 0);
        let mut memory: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        run_memory(&program, &mut memory).expect("runs");
        memory
    }

    #[test]
    fn memory_copy_moves_overlapping_ranges_like_memmove() {
        for (dst, src, len) in [
            (4, 0, 10),     // the destination starts inside the source
            (0, 4, 10),     // the source starts inside the destination
            (1, 0, 3000),   // a long shift up by one byte
            (0, 1, 3000),   // a long shift down by one byte
            (100, 100, 50), // the same range
            (200, 0, 100),  // disjoint
            (0, 200, 0),    // nothing
        ] {
            let mut want: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
            want.copy_within(src as usize..(src + len) as usize, dst as usize);
            assert_eq!(
                copy_in_memory(dst, src, len),
                want,
                "copy of {len} bytes from {src} to {dst}"
            );
        }
    }

    #[test]
    fn memory_fill_writes_exactly_the_range() {
        let insts = vec![
            konst(10, 0),
            konst(0x1AB, 1), // only the low byte counts
            konst(40, 2),
            Inst {
                op: Op::MemoryFill,
                src: vec![Reg(0), Reg(1), Reg(2)],
                dst: vec![],
                dst_ty: vec![],
            },
        ];
        let program = one_block(insts, 0);
        let mut memory: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        let mut want = memory.clone();
        want[10..50].fill(0xAB);
        run_memory(&program, &mut memory).expect("runs");
        assert_eq!(memory, want);
    }

    /// xorshift64*: the same small generator the engine fuzzer uses.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn leb(mut v: u32, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    fn sleb(mut v: i32, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            let done = (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0);
            out.push(if done { b } else { b | 0x80 });
            if done {
                return;
            }
        }
    }

    /// A module from `(section id, body)` pairs: magic, version, then each
    /// section with its length.
    fn module(sections: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0x00, b'a', b's', b'm', 1, 0, 0, 0];
        for (id, body) in sections {
            out.push(*id);
            leb(body.len() as u32, &mut out);
            out.extend_from_slice(body);
        }
        out
    }

    fn vec_of(items: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        leb(items.len() as u32, &mut out);
        for i in items {
            leb(*i, &mut out);
        }
        out
    }

    fn types(entries: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        leb(entries.len() as u32, &mut out);
        for e in entries {
            out.extend_from_slice(e);
        }
        out
    }

    /// One code entry with `locals` i32 locals and the given instruction bytes.
    fn body(locals: u32, code: &[u8]) -> Vec<u8> {
        let mut entry = Vec::new();
        leb(locals, &mut entry);
        if locals > 0 {
            entry.push(1);
            entry.push(0x7f);
        }
        entry.extend_from_slice(code);
        entry.push(0x0b);
        let mut out = Vec::new();
        leb(entry.len() as u32, &mut out);
        out.extend_from_slice(&entry);
        out
    }

    fn code(bodies: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        leb(bodies.len() as u32, &mut out);
        for b in bodies {
            out.extend_from_slice(b);
        }
        out
    }

    fn memory(min: u32) -> Vec<u8> {
        let mut out = vec![1, 0];
        leb(min, &mut out);
        out
    }

    fn global_i32(init: i32) -> Vec<u8> {
        let mut out = vec![1, 0x7f, 1, 0x41];
        sleb(init, &mut out);
        out.push(0x0b);
        out
    }

    /// Four modules that need no host function and no `call_indirect`, and
    /// between them cover loops, calls, globals, memory, bulk memory,
    /// division, select, rotations and 64-bit shifts -- everything the
    /// backends implement today.
    fn fuzz_seeds() -> Vec<(&'static str, Vec<u8>)> {
        let t_param = &[0x60, 1, 0x7f, 1, 0x7f][..]; // (i32) -> i32
        let t_none = &[0x60, 0, 1, 0x7f][..]; // () -> i32

        // sum(0..n) in a loop, then store a global and add a loaded value.
        let sum = body(
            1,
            &[
                0x02, 0x40, // block
                0x03, 0x40, // loop
                0x20, 0x00, // local.get 0
                0x45, // i32.eqz
                0x0d, 0x01, // br_if 1
                0x20, 0x01, // local.get 1
                0x20, 0x00, // local.get 0
                0x6a, // i32.add
                0x21, 0x01, // local.set 1
                0x20, 0x00, // local.get 0
                0x41, 0x01, // i32.const 1
                0x6b, // i32.sub
                0x21, 0x00, // local.set 0
                0x0c, 0x00, // br 0
                0x0b, // end loop
                0x0b, // end block
                0x20, 0x01, // local.get 1
            ],
        );
        let main_sum = body(
            0,
            &[
                0x41, 0x05, // i32.const 5
                0x24, 0x00, // global.set 0
                0x41, 0x00, // i32.const 0
                0x23, 0x00, // global.get 0
                0x36, 0x02, 0x00, // i32.store
                0x41, 0x03, // i32.const 3
                0x10, 0x00, // call 0
                0x41, 0x00, // i32.const 0
                0x28, 0x02, 0x00, // i32.load
                0x6a, // i32.add
            ],
        );
        let loops = module(&[
            (1, types(&[t_param, t_none])),
            (3, vec_of(&[0, 1])),
            (5, memory(1)),
            (6, global_i32(0)),
            (10, code(&[sum, main_sum])),
        ]);

        // fak(n) = n <= 1 ? 1 : n * fak(n - 1), plus 7 / 2 through memory.
        let fak = body(
            0,
            &[
                0x20, 0x00, 0x41, 0x01, 0x4c, // n <= 1
                0x04, 0x7f, // if (result i32)
                0x41, 0x01, // 1
                0x05, // else
                0x20, 0x00, // n
                0x20, 0x00, 0x41, 0x01, 0x6b, 0x10, 0x00, 0x6c, // n * fak(n - 1)
                0x0b, // end if
            ],
        );
        let main_div = body(
            0,
            &[
                0x41, 0x00, 0x41, 0x07, 0x41, 0x02, 0x6d, 0x36, 0x02, 0x00, // mem[0] = 7 / 2
                0x41, 0x00, 0x28, 0x02, 0x00, // i32.load 0
                0x41, 0x05, 0x10, 0x00, // fak(5)
                0x6a, // i32.add
            ],
        );
        let recursion = module(&[
            (1, types(&[t_param, t_none])),
            (3, vec_of(&[0, 1])),
            (5, memory(1)),
            (6, global_i32(0)),
            (10, code(&[fak, main_div])),
        ]);

        // Fill 16 bytes, copy them, and read one back.
        let bulk = body(
            0,
            &[
                0x41, 0x00, 0x41, 0x2a, 0x41, 0x10, 0xfc, 0x0b, 0x00, // fill(0, 42, 16)
                0x41, 0x20, 0x41, 0x00, 0x41, 0x10, 0xfc, 0x0a, 0x00, 0x00, // copy(32, 0, 16)
                0x41, 0x2f, 0x2d, 0x00, 0x00, // i32.load8_u 47
            ],
        );
        let bulk = module(&[
            (1, types(&[t_none])),
            (3, vec_of(&[0])),
            (5, memory(1)),
            (10, code(&[bulk])),
        ]);

        // select, a rotation, and a 64-bit shift wrapped back to i32.
        let mixed = body(
            0,
            &[
                0x41, 0x01, 0x41, 0x02, 0x41, 0x00, 0x1b, // select
                0x41, 0x03, 0x77, // i32.rotl 3
                0x42, 0x01, 0x42, 0x3f, 0x86, // i64.const 1 << 63
                0xa7, // i32.wrap_i64
                0x6a, // i32.add
            ],
        );
        let mixed = module(&[
            (1, types(&[t_none])),
            (3, vec_of(&[0])),
            (5, memory(1)),
            (10, code(&[mixed])),
        ]);

        vec![
            ("loop", loops),
            ("recursion", recursion),
            ("bulk", bulk),
            ("mixed", mixed),
        ]
    }

    /// The seeds themselves must be valid, compile on both backends and run;
    /// otherwise the fuzzer would only be measuring its own bad bytes.
    #[test]
    fn module_seeds_compile_and_run() {
        for (name, wasm) in fuzz_seeds() {
            let module = varde_wasm::decode(&wasm).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            varde_wasm::validate(&module).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let program =
                varde_aot::lower_x86_64(&module).unwrap_or_else(|e| panic!("{name}: {e}"));
            let code = compile(&program, 0).unwrap_or_else(|e| panic!("{name}: {e}"));
            varde_aot::aarch64::compile(&program, 0).unwrap_or_else(|e| panic!("{name}: {e}"));
            let fun = program
                .functions
                .iter()
                .find(|f| f.ty.params.is_empty())
                .unwrap_or_else(|| panic!("{name}: no zero-parameter function"))
                .index;
            let mut instance = vec![0u64; 1024];
            let mut memory = vec![0u8; 1 << 16];
            run(&code, fun, &[], &mut instance, &mut memory)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    /// Task 6: a mutated module may be rejected anywhere along the way, but
    /// whatever gets through must run to a result or a trap -- never a crash,
    /// a hang or a panic in the generated code.
    #[test]
    fn fuzz_mutants_never_crash_the_generated_code() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut seeds, mut compiled, mut returned, mut trapped, mut looped) = (0, 0, 0, 0, 0);
        for (name, wasm) in fuzz_seeds() {
            let mut used = false;
            for _ in 0..200 {
                let mut bytes = wasm.clone();
                for _ in 0..1 + rng.below(4) {
                    match rng.below(3) {
                        0 => {
                            let i = rng.below(bytes.len());
                            bytes[i] ^= 1 << rng.below(8);
                        }
                        1 => {
                            let i = rng.below(bytes.len());
                            bytes[i] = rng.below(256) as u8;
                        }
                        _ => {
                            let n = 1 + rng.below(bytes.len());
                            bytes.truncate(n);
                        }
                    }
                }
                let Ok(module) = varde_wasm::decode(&bytes) else {
                    continue;
                };
                if varde_wasm::validate(&module).is_err() {
                    continue;
                }
                let Ok(program) = varde_aot::lower_x86_64(&module) else {
                    continue;
                };
                let Ok(code) = compile(&program, 0) else {
                    continue;
                };
                // ARM64 has to encode the same program without panicking.
                if varde_aot::aarch64::compile(&program, 0).is_err() {
                    continue;
                }
                if code.entries.first().copied().flatten().is_none() {
                    continue;
                }
                compiled += 1;
                used = true;
                // Word 2 is the stack limit: a mutant whose base case vanished
                // then traps instead of running off the emulator stack.
                let mut instance = vec![0u64; 1024];
                instance[2] = (STACK - 4096) as u64;
                let mut memory = vec![0u8; 1 << 16];
                match run(&code, 0, &[], &mut instance, &mut memory) {
                    Ok(_) => returned += 1,
                    Err(e) if e.starts_with("trap ") => trapped += 1,
                    Err(e) if e.contains("ran out of steps") => looped += 1,
                    Err(e) => panic!("{name}: the generated code did not run: {e}"),
                }
            }
            if used {
                seeds += 1;
            }
        }
        println!(
            "fuzz: {seeds} seeds, {compiled} mutants compiled, {returned} returned, {trapped} trapped, {looped} ran out of steps"
        );
        assert!(
            compiled > 0,
            "no mutant got through validation and lowering"
        );
    }
    /// A table entry is (type index, code address); the emulator reads it from
    /// the same memory the linear accesses use.
    fn table_entry(memory: &mut [u8], at: usize, ty: u64, addr: u64) {
        memory[at..at + 8].copy_from_slice(&ty.to_le_bytes());
        memory[at + 8..at + 16].copy_from_slice(&addr.to_le_bytes());
    }

    fn indirect_program() -> Program {
        let callee = Function {
            index: 0,
            ty: FuncType {
                params: vec![ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::I32],
                insts: vec![konst(1, 1), num(0x6A, [0, 1], 2)],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let caller = Function {
            index: 1,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![],
                param_types: vec![],
                insts: vec![
                    konst(41, 0),
                    konst(0, 1),
                    Inst {
                        op: Op::CallIndirect { ty: 0, table: 0 },
                        src: vec![Reg(0), Reg(1)],
                        dst: vec![Reg(2)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        Program {
            functions: vec![callee, caller],
        }
    }

    #[test]
    fn indirect_calls_are_checked() {
        let program = indirect_program();
        let code = compile(&program, 0).expect("encodes");
        let entry = code.entries[0].expect("the callee has code") as u64;
        let mut memory = vec![0u8; 4096];
        let mut instance = vec![0u64; 1024];
        instance[4] = 1024;
        instance[5] = 1;

        table_entry(&mut memory, 1024, 0, entry);
        assert_eq!(
            run(&code, 1, &[], &mut instance, &mut memory).expect("runs"),
            42
        );

        // A different signature smells the same to the hardware, so the type
        // index is checked before the call.
        table_entry(&mut memory, 1024, 1, entry);
        let err = run(&code, 1, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 7"), "{err}");

        // And an index outside the table traps as well.
        table_entry(&mut memory, 1024, 0, entry);
        instance[5] = 0;
        let err = run(&code, 1, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 6"), "{err}");
    }

    #[test]
    fn br_table_carries_the_value_to_the_chosen_block() {
        // br_table (index 0, value 7) targeting block 1; block 2 is the
        // default and returns 99.
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![konst(7, 10), konst(0, 11)],
                        term: Terminator::BrTable {
                            index: Reg(11),
                            targets: vec![1],
                            default: 2,
                            args: vec![Reg(10)],
                        },
                    },
                    Block {
                        params: vec![Reg(20)],
                        param_types: vec![ValType::I32],
                        insts: vec![],
                        term: Terminator::Return(vec![Reg(20)]),
                    },
                    Block {
                        params: vec![Reg(22)],
                        param_types: vec![ValType::I32],
                        insts: vec![konst(99, 21)],
                        term: Terminator::Return(vec![Reg(21)]),
                    },
                ],
            }],
        };
        assert_eq!(run_program(&program, &[]), 7, "the chosen arm carries 7");
    }

    #[test]
    fn a_huge_memory_offset_traps_instead_of_wrapping() {
        // `offset` is unsigned. Adding it as a sign-extended immediate made
        // `0xffffffff + 4` wrap to 3, which slipped past the bounds check.
        let insts = vec![
            address_inst(0, 1),
            Inst {
                op: Op::Load(
                    LoadOp::I32,
                    MemArg {
                        align: 2,
                        offset: 0xFFFF_FFFF,
                    },
                ),
                src: vec![Reg(1)],
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let program = one_block(insts, 2);
        let mut memory = vec![0u8; 65_536];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }

    /// The shape of `switch.wast`'s `arg`: three arms that each carry a value
    /// and a default, dispatched on an index that is not the value.
    fn br_table_three_arms() -> Program {
        let arm = |value: i32, reg: u32| Block {
            params: vec![Reg(20)],
            param_types: vec![ValType::I32],
            insts: vec![konst(value, reg)],
            term: Terminator::Return(vec![Reg(reg)]),
        };
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![num(0x6A, [0, 0], 10)],
                        term: Terminator::BrTable {
                            index: Reg(0),
                            targets: vec![1, 2, 3],
                            default: 4,
                            args: vec![Reg(10)],
                        },
                    },
                    arm(100, 11),
                    arm(101, 12),
                    arm(102, 13),
                    arm(999, 14),
                ],
            }],
        }
    }

    #[test]
    fn br_table_with_three_arms_picks_the_matching_one() {
        let program = br_table_three_arms();
        assert_eq!(run_program(&program, &[0]), 100, "arm 0");
        assert_eq!(run_program(&program, &[1]), 101, "arm 1");
        assert_eq!(run_program(&program, &[2]), 102, "arm 2");
        assert_eq!(run_program(&program, &[3]), 999, "the default");
    }

    #[test]
    fn bit_counts_match_the_specification() {
        // clz(1) is 31, ctz(0x8000_0000) is 31 and popcnt(0xff) is 8.
        let insts = vec![
            konst(1, 10),
            Inst {
                op: Op::Num(0x67),
                src: vec![Reg(10)],
                dst: vec![Reg(11)],
                dst_ty: vec![ValType::I32],
            },
            konst(0x8000_0000u32 as i32, 12),
            Inst {
                op: Op::Num(0x68),
                src: vec![Reg(12)],
                dst: vec![Reg(13)],
                dst_ty: vec![ValType::I32],
            },
            konst(0xFF, 15),
            Inst {
                op: Op::Num(0x69),
                src: vec![Reg(15)],
                dst: vec![Reg(16)],
                dst_ty: vec![ValType::I32],
            },
            num(0x6A, [11, 13], 17), // 31 + 31 = 62
            num(0x6A, [17, 16], 18), // + 8 = 70
        ];
        check_value("bit_counts_match_the_specification", insts, 18, 70);
    }

    #[test]
    fn a_zero_counts_the_whole_width() {
        let insts = vec![
            Inst {
                op: Op::Const(Const::I64(0)),
                src: vec![],
                dst: vec![Reg(10)],
                dst_ty: vec![ValType::I64],
            },
            Inst {
                op: Op::Num(0x79),
                src: vec![Reg(10)],
                dst: vec![Reg(11)],
                dst_ty: vec![ValType::I64],
            },
        ];
        check_value("a_zero_counts_the_whole_width", insts, 11, 64);
    }

    #[test]
    fn a_variable_shift_reads_its_count_first() {
        // The count lives in whichever register the allocator picked, so it
        // has to survive moving the value into `rax`.
        let program = Program {
            functions: vec![function(
                0,
                vec![ValType::I32, ValType::I32],
                vec![ValType::I32],
                vec![num(0x74, [0, 1], 2)], // i32.shl
                2,
            )],
        };
        assert_eq!(run_program(&program, &[1, 0]), 1, "a shift by zero");
        assert_eq!(run_program(&program, &[1, 1]), 2, "a shift by one");
        assert_eq!(
            run_program(&program, &[0x8000_0000u64, 1]),
            0,
            "the top bit falls out"
        );
    }

    #[test]
    fn the_signed_remainder_of_the_smallest_value_is_zero() {
        // i32.rem_s(MIN, -1) is 0. The hardware faults on it, so the code has
        // to answer without dividing.
        let program = Program {
            functions: vec![function(
                0,
                vec![ValType::I32, ValType::I32],
                vec![ValType::I32],
                vec![num(0x6F, [0, 1], 2)], // i32.rem_s
                2,
            )],
        };
        assert_eq!(run_program(&program, &[i32::MIN as u64, -1i64 as u64]), 0);
    }

    /// Builds `i64 -> f32` out of `src` and reads the bits of the result.
    fn convert_single_bits(op: u8, src: i64) -> u64 {
        let insts = vec![
            Inst {
                op: Op::Const(Const::I64(src)),
                src: Vec::new(),
                dst: vec![Reg(100)],
                dst_ty: vec![ValType::I64],
            },
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![ValType::F32],
            },
            Inst {
                op: Op::Num(0xBC),
                src: vec![Reg(101)],
                dst: vec![Reg(102)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, 102)],
        };
        run_program(&program, &[]) & 0xFFFF_FFFF
    }

    #[test]
    fn single_precision_converts_round_once() {
        // These sit on an f32 tie once halved (or just beside it), so a trip
        // through a double would round twice and land an ulp off.
        let unsigned = [
            0x0020_0000_2000_0001i64,
            0x7FFF_FFBF_FFFF_FFFFu64 as i64,
            0x8000_0080_0000_0001u64 as i64,
            0xFFFF_FE80_0000_0001u64 as i64,
            -1,
            i64::MIN,
        ];
        for src in unsigned {
            assert_eq!(
                convert_single_bits(0xB5, src),
                (src as u64 as f32).to_bits() as u64,
                "f32.convert_i64_u({src:#x})"
            );
        }
        // The specification's own answer for the tie above 2^63.
        assert_eq!(
            convert_single_bits(0xB5, 0x8000_0080_0000_0001u64 as i64),
            0x5F00_0001
        );
        let signed = [
            i64::MIN,
            i64::MAX,
            -9007199254740993,
            9007199254740993,
            -1,
            16777217,
        ];
        for src in signed {
            assert_eq!(
                convert_single_bits(0xB4, src),
                (src as f32).to_bits() as u64,
                "f32.convert_i64_s({src})"
            );
        }
    }

    #[test]
    fn saturating_truncation_clamps_instead_of_trapping() {
        // Each row is: opcode, result width, input bits for 2.5, NaN, +inf and
        // -inf, then the four answers the specification asks for.
        const F64_2_5: u64 = 0x4004_0000_0000_0000;
        const F64_NAN: u64 = 0x7FF8_0000_0000_0000;
        const F64_INF: u64 = 0x7FF0_0000_0000_0000;
        const F64_NEG_INF: u64 = 0xFFF0_0000_0000_0000;
        const F32_2_5: u64 = 0x4020_0000;
        const F32_NAN: u64 = 0x7FC0_0000;
        const F32_INF: u64 = 0x7F80_0000;
        const F32_NEG_INF: u64 = 0xFF80_0000;
        type Row = (u32, ValType, ValType, [u64; 4], [u64; 4]);
        let rows: [Row; 8] = [
            (
                0,
                ValType::F32,
                ValType::I32,
                [F32_2_5, F32_NAN, F32_INF, F32_NEG_INF],
                [2, 0, 0x7FFF_FFFF, 0x8000_0000],
            ),
            (
                1,
                ValType::F32,
                ValType::I32,
                [F32_2_5, F32_NAN, F32_INF, F32_NEG_INF],
                [2, 0, 0xFFFF_FFFF, 0],
            ),
            (
                2,
                ValType::F64,
                ValType::I32,
                [F64_2_5, F64_NAN, F64_INF, F64_NEG_INF],
                [2, 0, 0x7FFF_FFFF, 0x8000_0000],
            ),
            (
                3,
                ValType::F64,
                ValType::I32,
                [F64_2_5, F64_NAN, F64_INF, F64_NEG_INF],
                [2, 0, 0xFFFF_FFFF, 0],
            ),
            (
                4,
                ValType::F32,
                ValType::I64,
                [F32_2_5, F32_NAN, F32_INF, F32_NEG_INF],
                [2, 0, i64::MAX as u64, i64::MIN as u64],
            ),
            (
                5,
                ValType::F32,
                ValType::I64,
                [F32_2_5, F32_NAN, F32_INF, F32_NEG_INF],
                [2, 0, u64::MAX, 0],
            ),
            (
                6,
                ValType::F64,
                ValType::I64,
                [F64_2_5, F64_NAN, F64_INF, F64_NEG_INF],
                [2, 0, i64::MAX as u64, i64::MIN as u64],
            ),
            (
                7,
                ValType::F64,
                ValType::I64,
                [F64_2_5, F64_NAN, F64_INF, F64_NEG_INF],
                [2, 0, u64::MAX, 0],
            ),
        ];
        for (op, from, to, inputs, wants) in rows {
            for (input, want) in inputs.iter().zip(&wants) {
                let program = Program {
                    functions: vec![function(
                        0,
                        vec![from],
                        vec![to],
                        vec![Inst {
                            op: Op::TruncSat(op),
                            src: vec![Reg(0)],
                            dst: vec![Reg(1)],
                            dst_ty: vec![to],
                        }],
                        1,
                    )],
                };
                assert_eq!(
                    run_program(&program, &[*input]),
                    *want,
                    "opcode {op} on {input:#x}"
                );
            }
        }
    }
    /// The overflow tests (`I64_ADD_OVERFLOWS` and its siblings) with register
    /// operands, as a value (`setcc`) and as a branch whose value instruction
    /// is not right before it (so the flag has to be recomputed).
    #[test]
    fn overflow_tests_with_register_operands_match_checked_arithmetic() {
        const PROBES: [i64; 14] = [
            0,
            1,
            -1,
            2,
            -2,
            1 << 31,
            -(1 << 31),
            1 << 32,
            3_037_000_499,
            3_037_000_500,
            -3_037_000_500,
            i64::MAX,
            i64::MIN,
            i64::MAX / 2 + 1,
        ];
        let int = |op: u8, src: [u32; 2], dst: u32, ty: ValType| Inst {
            op: Op::Num(op),
            src: vec![Reg(src[0]), Reg(src[1])],
            dst: vec![Reg(dst)],
            dst_ty: vec![ty],
        };
        let two = |insts: Vec<Inst>, term: Terminator, rest: Vec<Block>, result: ValType| {
            let mut blocks = vec![Block {
                params: vec![Reg(0), Reg(1)],
                param_types: vec![ValType::I64, ValType::I64],
                insts,
                term,
            }];
            blocks.extend(rest);
            Program {
                functions: vec![Function {
                    index: 0,
                    ty: FuncType {
                        params: vec![ValType::I64, ValType::I64],
                        results: vec![result],
                    },
                    entry: 0,
                    blocks,
                }],
            }
        };
        type Checked = fn(i64, i64) -> Option<i64>;
        let ops: [(u8, u8, Checked); 3] = [
            (0xF0, 0x7C, i64::checked_add),
            (0xF1, 0x7D, i64::checked_sub),
            (0xF2, 0x7E, i64::checked_mul),
        ];
        for (flag_op, value_op, checked) in ops {
            // The flag as a value.
            let as_value = two(
                vec![int(flag_op, [0, 1], 2, ValType::I32)],
                Terminator::Return(vec![Reg(2)]),
                vec![],
                ValType::I32,
            );
            // The flag as a branch condition, an unrelated instruction between
            // the value and the test.
            let as_branch = two(
                vec![
                    int(value_op, [0, 1], 2, ValType::I64),
                    int(0x85, [2, 0], 3, ValType::I64),
                    int(flag_op, [0, 1], 4, ValType::I32),
                ],
                Terminator::BrIf {
                    cond: Reg(4),
                    target: 1,
                    args: vec![],
                    other: 2,
                },
                vec![
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![],
                        term: Terminator::Unreachable,
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![],
                        term: Terminator::Return(vec![Reg(2)]),
                    },
                ],
                ValType::I64,
            );
            let value_code = compile(&as_value, 0).expect("encodes");
            let branch_code = compile(&as_branch, 0).expect("encodes");
            for a in PROBES {
                for b in PROBES {
                    let mut instance = [0u64; 64];
                    let mut memory = vec![0u8; 1 << 16];
                    let args = [a as u64, b as u64];
                    let got = run(&value_code, 0, &args, &mut instance, &mut memory).expect("runs");
                    let overflow = checked(a, b).is_none();
                    assert_eq!(got & 1, u64::from(overflow), "{flag_op:#x} {a} {b}");
                    let got = run(&branch_code, 0, &args, &mut instance, &mut memory);
                    match checked(a, b) {
                        Some(v) => assert_eq!(got, Ok(v as u64), "{value_op:#x} {a} {b}"),
                        None => assert!(got.is_err(), "{value_op:#x} {a} {b}: {got:?}"),
                    }
                }
            }
        }
    }
}
