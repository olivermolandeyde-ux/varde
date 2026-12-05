// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V6: the decoder reads every module the compiler makes, and no input
//! makes it panic.

use std::path::Path;

use varde_wasm::{Instr, decode};

fn compile(src: &str) -> Vec<u8> {
    match varde_cli::compile(src) {
        Ok(wasm) => wasm,
        Err(e) => panic!("{e:?}"),
    }
}

/// Decodes and checks what must hold for every module we make.
fn check(wasm: &[u8], what: &str) {
    let m = decode(wasm).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(m.funcs.len(), m.codes.len(), "{what}");
    for (i, body) in m.codes.iter().enumerate() {
        assert!(
            matches!(body.instrs.last(), Some(Instr::End)),
            "{what}: body {i} does not end"
        );
        assert!(
            body.instrs.iter().filter(|x| **x == Instr::End).count()
                >= body
                    .instrs
                    .iter()
                    .filter(|x| matches!(x, Instr::Block(_) | Instr::Loop(_) | Instr::If(_)))
                    .count(),
            "{what}: body {i} has unbalanced blocks"
        );
    }
    assert!(
        m.funcs.iter().all(|t| (*t as usize) < m.types.len()),
        "{what}"
    );
}

#[test]
fn hello_world_decodes() {
    let wasm = compile("fn main() { print(\"hei\") }");
    let m = decode(&wasm).expect("decodes");
    assert_eq!(m.version, 1);
    let log = m
        .imports
        .iter()
        .find(|i| i.name == "log_write")
        .expect("the log import");
    assert_eq!(log.module, "tindr");
    assert!(matches!(log.ty, varde_wasm::ExternType::Func(_)));
    assert!(
        m.exports
            .iter()
            .any(|e| e.name == "memory" && e.kind == varde_wasm::ExternKind::Memory)
    );
    assert!(
        m.exports
            .iter()
            .any(|e| e.name == "main" && e.kind == varde_wasm::ExternKind::Func)
    );
    assert!(!m.data.is_empty(), "the text lives in a data segment");
}

#[test]
fn every_run_test_decodes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("tests/run") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("readable");
        let wasm = varde_cli::compile(&src).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        check(&wasm, &path.display().to_string());
        seen += 1;
    }
    assert!(seen >= 40, "only {seen} run tests found");
}

#[test]
fn every_main_example_decodes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("examples") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        // Only the examples with expected output have a `fn main`.
        if path.with_extension("expected").exists() {
            let src = std::fs::read_to_string(&path).expect("readable");
            let wasm =
                varde_cli::compile(&src).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            check(&wasm, &path.display().to_string());
            seen += 1;
        }
    }
    assert!(seen >= 10, "only {seen} examples with main found");
}

#[test]
fn prefixes_and_mutations_never_panic() {
    let wasm = compile(
        "enum F: Error { nei }\nfn f(n: Int) throws -> Int {\n    if n > 3 { throw F.nei }\n    n * 2\n}\nfn main() {\n    var t = \"\"\n    for i in 0..<5 {\n        t += \"\\(try? f(i) ?? -1)\"\n    }\n    print(t)\n}\n",
    );
    // Every prefix: either an error or a self-consistent module.
    for n in 0..wasm.len() {
        if let Ok(m) = decode(&wasm[..n]) {
            assert_eq!(m.funcs.len(), m.codes.len(), "prefix {n}");
        }
    }
    assert!(decode(&wasm).is_ok());
    // Deterministic mutations: flip bits in one or two bytes, or cut short.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut ok = 0;
    for _ in 0..20_000 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let mut m = wasm.clone();
        let i = (state >> 33) as usize % m.len();
        let bit = 1u8 << ((state >> 27) as u8 % 8);
        m[i] ^= bit;
        if state & 4 == 0 {
            let j = (state >> 13) as usize % m.len();
            m[j] = (state >> 41) as u8;
        }
        if state & 8 == 0 {
            m.truncate(i.max(8));
        }
        if let Ok(module) = decode(&m) {
            assert_eq!(module.funcs.len(), module.codes.len());
            ok += 1;
        }
    }
    assert!(ok < 20_000, "no mutation was rejected");
}

#[test]
fn arbitrary_bytes_never_panic() {
    // Half of the inputs start with a correct header, so the sections are
    // what gets exercised; the rest is noise from the first byte.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut ok = 0;
    for round in 0..20_000u32 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let len = (state >> 20) as usize % 512;
        let mut bytes = Vec::with_capacity(len);
        for _ in 0..len {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            bytes.push((state >> 33) as u8);
        }
        if round % 2 == 0 && bytes.len() >= 8 {
            bytes[0..8].copy_from_slice(b"\0asm\x01\0\0\0");
        }
        if let Ok(m) = decode(&bytes) {
            assert_eq!(m.funcs.len(), m.codes.len());
            ok += 1;
        }
    }
    assert!(ok < 20_000, "no random input was rejected");
}

#[test]
fn bad_modules_are_rejected_with_a_position() {
    use varde_wasm::ErrorKind;
    assert_eq!(decode(&[]).unwrap_err().kind, ErrorKind::UnexpectedEnd);
    assert_eq!(decode(b"wasm").unwrap_err().kind, ErrorKind::BadMagic);
    let mut wrong_version = b"\0asm".to_vec();
    wrong_version.extend_from_slice(&[2, 0, 0, 0]);
    assert_eq!(
        decode(&wrong_version).unwrap_err().kind,
        ErrorKind::BadVersion(2)
    );
    // A section id that does not exist, and one after a higher id.
    let mut bad_id = b"\0asm".to_vec();
    bad_id.extend_from_slice(&[1, 0, 0, 0, 13, 1, 0]);
    assert_eq!(
        decode(&bad_id).unwrap_err().kind,
        ErrorKind::BadSectionId(13)
    );
    let mut out_of_order = b"\0asm".to_vec();
    out_of_order.extend_from_slice(&[1, 0, 0, 0, 3, 1, 0, 1, 1, 0]);
    assert_eq!(
        decode(&out_of_order).unwrap_err().kind,
        ErrorKind::SectionsOutOfOrder(1)
    );
    // A length that runs past the end.
    let mut long = b"\0asm".to_vec();
    long.extend_from_slice(&[1, 0, 0, 0, 1, 0x7f]);
    assert_eq!(decode(&long).unwrap_err().kind, ErrorKind::UnexpectedEnd);
    // A LEB128 with too many bytes.
    let mut leb = b"\0asm".to_vec();
    leb.extend_from_slice(&[1, 0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    assert_eq!(decode(&leb).unwrap_err().kind, ErrorKind::BadLeb);
}

/// `memory.copy` and `memory.fill` carry reserved zero memory indices; when
/// the decoder forgot them, the zeros read back as `unreachable`.
#[test]
fn bulk_memory_immediates_are_consumed() {
    let mut body = vec![0x00]; // no locals
    body.extend_from_slice(&[0x41, 0, 0x41, 0, 0x41, 4, 0xfc, 10, 0, 0]);
    body.extend_from_slice(&[0x41, 0, 0x41, 1, 0x41, 4, 0xfc, 11, 0]);
    body.push(0x0b);

    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    wasm.extend_from_slice(&[0x01, 0x04, 0x01, 0x60, 0x00, 0x00]); // () -> ()
    wasm.extend_from_slice(&[0x03, 0x02, 0x01, 0x00]); // one function, type 0
    wasm.push(0x0a);
    wasm.push(body.len() as u8 + 2);
    wasm.push(1);
    wasm.push(body.len() as u8);
    wasm.extend(body);

    let m = decode(&wasm).expect("decodes");
    let instrs = &m.codes[0].instrs;
    assert!(
        !instrs
            .iter()
            .any(|i| matches!(i, varde_wasm::Instr::Unreachable)),
        "stray instructions: {instrs:?}"
    );
    assert!(
        instrs
            .iter()
            .any(|i| matches!(i, varde_wasm::Instr::MemoryCopy))
    );
    assert!(
        instrs
            .iter()
            .any(|i| matches!(i, varde_wasm::Instr::MemoryFill))
    );
    assert_eq!(instrs.len(), 9, "{instrs:?}");
}
