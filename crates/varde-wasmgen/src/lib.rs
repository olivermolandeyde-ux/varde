// SPDX-License-Identifier: Apache-2.0
//! Encodes a `varde_ir::Module` as a WebAssembly binary module.
//! Written from the WebAssembly Core Specification, binary format chapter.

use varde_ir::{Inst, Module};
use varde_rt::{ENTRY, HOST_MODULE, LOG_HANDLE, LOG_WRITE, MEMORY};

/// String data starts here so that address 0 is never a valid string.
const DATA_BASE: usize = 16;
const PAGE: usize = 65536;

/// Function index space: import 0 is `log_write`, then the module's own.
const IMPORTS: usize = 1;

pub fn emit(module: &Module) -> Vec<u8> {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for s in &module.strings {
        offsets.push(DATA_BASE + data.len());
        data.extend_from_slice(s.as_bytes());
    }

    let mut out = b"\0asm\x01\0\0\0".to_vec();

    // Type section: 0 = (i32, i32, i32) -> (), 1 = () -> ().
    section(&mut out, 1, &[2, 0x60, 3, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0]);

    let mut imports = vec![1];
    name(&mut imports, HOST_MODULE);
    name(&mut imports, LOG_WRITE);
    imports.extend([0x00, 0]); // func, type 0
    section(&mut out, 2, &imports);

    let mut funcs = Vec::new();
    uleb(&mut funcs, module.funcs.len());
    funcs.extend(module.funcs.iter().map(|_| 1u8)); // all type 1
    section(&mut out, 3, &funcs);

    let mut memory = vec![1, 0x00]; // one memory, no maximum
    uleb(&mut memory, (DATA_BASE + data.len()).div_ceil(PAGE));
    section(&mut out, 5, &memory);

    let mut exports = vec![2];
    name(&mut exports, MEMORY);
    exports.extend([0x02, 0]);
    name(&mut exports, ENTRY);
    exports.push(0x00);
    uleb(&mut exports, IMPORTS + module.main);
    section(&mut out, 7, &exports);

    let mut code = Vec::new();
    uleb(&mut code, module.funcs.len());
    for f in &module.funcs {
        let mut body = vec![0]; // no locals
        for inst in &f.body {
            match *inst {
                Inst::Log(s) => {
                    body.push(0x41); // i32.const
                    sleb(&mut body, LOG_HANDLE as i64);
                    body.push(0x41);
                    sleb(&mut body, offsets[s] as i64);
                    body.push(0x41);
                    sleb(&mut body, module.strings[s].len() as i64);
                    body.extend([0x10, 0]); // call log_write
                }
                Inst::Call(target) => {
                    body.push(0x10);
                    uleb(&mut body, IMPORTS + target);
                }
            }
        }
        body.push(0x0b); // end
        uleb(&mut code, body.len());
        code.extend(body);
    }
    section(&mut out, 10, &code);

    if !data.is_empty() {
        let mut seg = vec![1, 0x00, 0x41]; // one active segment, memory 0, i32.const
        sleb(&mut seg, DATA_BASE as i64);
        seg.push(0x0b);
        uleb(&mut seg, data.len());
        seg.extend(data);
        section(&mut out, 11, &seg);
    }
    out
}

fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    uleb(out, body.len());
    out.extend_from_slice(body);
}

fn name(out: &mut Vec<u8>, s: &str) {
    uleb(out, s.len());
    out.extend_from_slice(s.as_bytes());
}

fn uleb(out: &mut Vec<u8>, mut v: usize) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            return out.push(byte);
        }
        out.push(byte | 0x80);
    }
}

fn sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if (v == 0 && byte & 0x40 == 0) || (v == -1 && byte & 0x40 != 0) {
            return out.push(byte);
        }
        out.push(byte | 0x80);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128_matches_spec_examples() {
        let mut u = Vec::new();
        uleb(&mut u, 624485);
        assert_eq!(u, [0xe5, 0x8e, 0x26]);
        let mut s = Vec::new();
        sleb(&mut s, -123456);
        assert_eq!(s, [0xc0, 0xbb, 0x78]);
        let mut small = Vec::new();
        sleb(&mut small, 64);
        assert_eq!(small, [0xc0, 0x00]);
    }
}
