// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! D85: the generated x86-64 machine code, decoded by LLVM.
//!
//! This is **not** native execution. It is an independent *decoder* looking at
//! the bytes our encoder emits: the emulator that the other x86-64 tests use was
//! written by the same people as the encoder, so a shared misreading of the
//! manual would pass both. LLVM's disassembler has no such history.
//!
//! The tests need `clang` and `llvm-objdump` (`just x86-static`), so they are
//! ignored by default.

#[path = "support/programs.rs"]
mod programs;

use std::path::Path;
use std::process::Command;

use programs::*;
use varde_aot::x86_64::{Code, compile};
use varde_aot::{Inst, Op, Program, Reg};
use varde_wasm::ValType;

/// One decoded instruction.
struct Insn {
    at: usize,
    bytes: Vec<u8>,
    text: String,
}

fn objdump() -> String {
    for candidate in ["llvm-objdump", "objdump"] {
        if Command::new(candidate).arg("--version").output().is_ok() {
            return candidate.to_string();
        }
    }
    let out = Command::new("xcrun")
        .args(["--find", "llvm-objdump"])
        .output()
        .expect("llvm-objdump was not found");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// Decodes `text` as x86-64 with LLVM.
fn disassemble(text: &[u8], dir: &Path, name: &str) -> Vec<Insn> {
    std::fs::write(dir.join(format!("{name}.bin")), text).unwrap();
    std::fs::write(
        dir.join(format!("{name}.s")),
        format!("    .text\n    .incbin \"{name}.bin\"\n"),
    )
    .unwrap();
    let status = Command::new("clang")
        .current_dir(dir)
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(format!("{name}.s"))
        .arg("-o")
        .arg(format!("{name}.o"))
        .status()
        .expect("clang was not found");
    assert!(status.success(), "clang failed");
    let out = Command::new(objdump())
        .current_dir(dir)
        .arg("-d")
        .arg(format!("{name}.o"))
        .output()
        .expect("objdump");
    let listing = String::from_utf8(out.stdout).unwrap();
    let mut insns = Vec::new();
    for line in listing.lines() {
        // `   1c: 48 89 e5        mov rbp, rsp`
        let Some((addr, rest)) = line.trim_start().split_once(':') else {
            continue;
        };
        let Ok(at) = usize::from_str_radix(addr.trim(), 16) else {
            continue;
        };
        let rest = rest.trim_start_matches([' ', '\t']);
        let mut bytes = Vec::new();
        let mut tail = rest;
        loop {
            let tok: String = tail.chars().take(2).collect();
            let more = tail.chars().nth(2).is_none_or(|c| c == ' ' || c == '\t');
            if tok.len() == 2 && tok.chars().all(|c| c.is_ascii_hexdigit()) && more {
                bytes.push(u8::from_str_radix(&tok, 16).unwrap());
                tail = tail[2..].trim_start_matches(' ');
            } else {
                break;
            }
        }
        insns.push(Insn {
            at,
            bytes,
            text: tail.trim().to_string(),
        });
    }
    insns
}

/// Checks what any listing of valid code satisfies and returns it.
fn decode_checked(code: &Code, dir: &Path, name: &str) -> Vec<Insn> {
    let insns = disassemble(&code.text, dir, name);
    assert!(!insns.is_empty(), "{name}: nothing decoded");
    let mut next = 0;
    for i in &insns {
        assert!(
            !i.text.contains("<unknown>") && !i.text.contains("(bad)") && !i.bytes.is_empty(),
            "{name}: an invalid instruction at {:#x}: {}",
            i.at,
            i.text
        );
        assert_eq!(i.at, next, "{name}: the decoder lost sync at {:#x}", i.at);
        assert_eq!(
            &code.text[i.at..i.at + i.bytes.len()],
            &i.bytes[..],
            "{name}: the listing does not match the bytes at {:#x}",
            i.at
        );
        next = i.at + i.bytes.len();
    }
    assert_eq!(next, code.text.len(), "{name}: trailing bytes");
    // The entry offsets our encoder reports are instruction boundaries.
    let starts: std::collections::HashSet<usize> = insns.iter().map(|i| i.at).collect();
    for (what, table) in [("external", &code.entries), ("internal", &code.internal)] {
        for (f, e) in table.iter().enumerate() {
            if let Some(e) = e {
                assert!(
                    starts.contains(&(*e as usize)),
                    "{name}: the {what} entry of function {f} is not an instruction start"
                );
            }
        }
    }
    insns
}

/// Programs from the ABI tests: both external boundaries, every signature.
fn abi_programs() -> Vec<(String, Program, u32)> {
    let mut all = Vec::new();
    for boundary in [Boundary::Host, Boundary::Grow] {
        let imports = u32::from(boundary == Boundary::Host);
        for (k, params) in alignment_signatures().into_iter().enumerate() {
            for ty in [ValType::I64, ValType::F64] {
                let f = with_external_call(imports, &params, boundary, ty);
                all.push((
                    format!("abi-{boundary:?}-{k}-{ty:?}"),
                    Program { functions: vec![f] },
                    imports,
                ));
            }
        }
        for n in [6u32, 9, 14] {
            all.push((
                format!("pressure-{boundary:?}-{n}"),
                Program {
                    functions: vec![pressure(imports, n, 1, boundary)],
                },
                imports,
            ));
        }
    }
    all.push(("recursion".into(), recursive_program(), 1));
    // An indirect call.
    let params = [ValType::I64, ValType::I64];
    let callee = with_external_call(1, &params, Boundary::Host, ValType::I64);
    let caller = with_params(
        2,
        &params,
        ValType::I64,
        vec![
            typed_const(I32, 0, 3),
            Inst {
                op: Op::CallIndirect { ty: 0, table: 0 },
                src: vec![Reg(0), Reg(1), Reg(3)],
                dst: vec![Reg(4)],
                dst_ty: vec![ValType::I64],
            },
        ],
        4,
    );
    all.push((
        "indirect".into(),
        Program {
            functions: vec![callee, caller],
        },
        1,
    ));
    all
}

/// Every `.varde` program of the run and example corpora, compiled to x86-64.
fn corpus() -> Vec<(String, Program, u32)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for dir in ["tests/run", "examples"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir))
            .expect("directory")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        names.sort();
        for p in names {
            let Ok(src) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Ok(wasm) = varde_cli::compile(&src) else {
                continue;
            };
            let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
            let Ok(m) = varde_wasm::decode(bytes) else {
                continue;
            };
            let Ok(program) = varde_aot::lower_x86_64(&m) else {
                continue;
            };
            let imports = m
                .imports
                .iter()
                .filter(|i| matches!(i.ty, varde_wasm::ExternType::Func(_)))
                .count() as u32;
            found.push((p.display().to_string(), program, imports));
        }
    }
    found
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("varde-x86-disasm-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A `call` through a register: `FF /2` with an optional REX prefix.
fn is_call_reg(i: &Insn) -> bool {
    let b = &i.bytes;
    (b.len() == 2 && b[0] == 0xFF && b[1] & 0xF8 == 0xD0)
        || (b.len() == 3 && b[0] & 0xF0 == 0x40 && b[1] == 0xFF && b[2] & 0xF8 == 0xD0)
}

#[test]
#[ignore = "needs clang and llvm-objdump (just x86-static)"]
fn llvm_decodes_all_generated_code_and_agrees_with_every_entry_offset() {
    let dir = scratch("decode");
    let mut programs = abi_programs();
    programs.extend(corpus());
    let (mut functions, mut instructions) = (0usize, 0usize);
    for (k, (name, program, imports)) in programs.iter().enumerate() {
        let Ok(code) = compile(program, *imports) else {
            continue;
        };
        let insns = decode_checked(&code, &dir, &format!("p{k}"));
        functions += code.entries.iter().flatten().count();
        instructions += insns.len();
        let _ = name;
    }
    eprintln!("decoded {functions} functions, {instructions} instructions: no invalid instruction");
    assert!(functions > 500, "{functions}");
    assert!(instructions > 20_000, "{instructions}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs clang and llvm-objdump (just x86-static)"]
fn every_call_through_a_register_is_an_aligned_external_call_or_an_indirect_call() {
    let dir = scratch("calls");
    // `mov rax, rsp; and rsp, -16; sub rsp, 16; mov [rsp], rax` before, and
    // `mov rsp, [rsp]` after, as decoded by LLVM rather than assumed.
    let before: [&[u8]; 4] = [
        &[0x48, 0x89, 0xE0],
        &[0x48, 0x83, 0xE4, 0xF0],
        &[0x48, 0x83, 0xEC, 0x10],
        &[0x48, 0x89, 0x84, 0x24, 0, 0, 0, 0],
    ];
    let after: &[u8] = &[0x48, 0x8B, 0xA4, 0x24, 0, 0, 0, 0];
    // `mov r11, [rcx+8]` loads the code address of a call_indirect target.
    let indirect_load: &[u8] = &[0x4C, 0x8B, 0x99, 0x08, 0, 0, 0];
    let (mut external, mut indirect) = (0, 0);
    let mut programs = abi_programs();
    programs.extend(corpus());
    for (k, (name, program, imports)) in programs.iter().enumerate() {
        let Ok(code) = compile(program, *imports) else {
            continue;
        };
        let insns = decode_checked(&code, &dir, &format!("c{k}"));
        for (n, i) in insns.iter().enumerate() {
            if !is_call_reg(i) {
                continue;
            }
            let aligned = n >= 4
                && (0..4).all(|j| insns[n - 4 + j].bytes == before[j])
                && insns.get(n + 1).is_some_and(|x| x.bytes == after);
            let is_indirect = n >= 1 && insns[n - 1].bytes == indirect_load;
            assert!(
                aligned || is_indirect,
                "{name}: a call through a register at {:#x} ({}) is neither an aligned \\
                 external call nor a call_indirect",
                i.at,
                i.text
            );
            assert!(!(aligned && is_indirect));
            if aligned {
                external += 1;
            } else {
                indirect += 1;
            }
        }
    }
    eprintln!("{external} aligned external call sites, {indirect} indirect call sites");
    assert!(external > 50, "{external}");
    assert!(indirect >= 1, "{indirect}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs clang and llvm-objdump (just x86-static)"]
fn the_native_test_stubs_match_their_assembly_source() {
    // The checked-in bytes (`native/x86_stubs.rs`) must be what LLVM makes of the
    // source (`native/x86_stubs.s`): regenerate and compare.
    let dir = scratch("stubs");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/native");
    let out = dir.join("x86_stubs.rs");
    let status = Command::new("sh")
        .arg(root.join("gen_x86_stubs.sh"))
        .arg(&out)
        .status()
        .expect("sh");
    assert!(status.success(), "gen_x86_stubs.sh failed");
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        std::fs::read_to_string(root.join("x86_stubs.rs")).unwrap(),
        "x86_stubs.rs is stale: run tests/native/gen_x86_stubs.sh"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
