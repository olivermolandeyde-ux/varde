// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A tiny WebAssembly module builder for the validator and interpreter
//! tests: just enough sections to write the cases by hand.
#![allow(dead_code)]

pub const I32: u8 = 0x7f;
pub const I64: u8 = 0x7e;

pub fn leb(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

pub fn sleb(mut v: i64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0);
        out.push(if done { b } else { b | 0x80 });
        if done {
            return;
        }
    }
}

fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    leb(body.len() as u32, out);
    out.extend_from_slice(body);
}

/// Types, functions with bodies, globals, one memory, one table and an
/// export of function 0 as `main`.
#[derive(Default)]
pub struct Mod {
    types: Vec<(Vec<u8>, Vec<u8>)>,
    funcs: Vec<u32>,
    table_min: u32,
    table_funcs: Vec<u32>,
    memory: bool,
    globals: Vec<(u8, bool)>,
    bodies: Vec<Vec<u8>>,
}

impl Mod {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ty(&mut self, params: &[u8], results: &[u8]) -> u32 {
        self.types.push((params.to_vec(), results.to_vec()));
        (self.types.len() - 1) as u32
    }

    pub fn global(&mut self, ty: u8, mutable: bool) {
        self.globals.push((ty, mutable));
    }

    pub fn memory(&mut self) {
        self.memory = true;
    }

    /// A table of `funcs.len()` slots, filled by one active element segment.
    pub fn table(&mut self, funcs: &[u32]) {
        self.table_min = funcs.len() as u32;
        self.table_funcs = funcs.to_vec();
    }

    /// A table with slots but no element segment: every slot is null.
    pub fn bare_table(&mut self, slots: u32) {
        self.table_min = slots;
    }

    /// Adds a function; instructions are raw opcodes, `end` is appended.
    pub fn func(&mut self, ty: u32, instrs: &[u8]) {
        self.funcs.push(ty);
        let mut body = Vec::new();
        leb(0, &mut body);
        body.extend_from_slice(instrs);
        body.push(0x0b);
        self.bodies.push(body);
    }

    pub fn build(&self) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();

        let mut s = Vec::new();
        leb(self.types.len() as u32, &mut s);
        for (p, r) in &self.types {
            s.push(0x60);
            leb(p.len() as u32, &mut s);
            s.extend_from_slice(p);
            leb(r.len() as u32, &mut s);
            s.extend_from_slice(r);
        }
        section(&mut out, 1, &s);

        let mut s = Vec::new();
        leb(self.funcs.len() as u32, &mut s);
        for t in &self.funcs {
            leb(*t, &mut s);
        }
        section(&mut out, 3, &s);

        if self.table_min > 0 {
            let mut s = vec![1, 0x70, 0x00];
            leb(self.table_min, &mut s);
            section(&mut out, 4, &s);
        }

        if self.memory {
            let mut s = Vec::new();
            leb(1, &mut s);
            s.push(0);
            leb(1, &mut s);
            section(&mut out, 5, &s);
        }

        if !self.globals.is_empty() {
            let mut s = Vec::new();
            leb(self.globals.len() as u32, &mut s);
            for (ty, mutable) in &self.globals {
                s.push(*ty);
                s.push(u8::from(*mutable));
                s.extend_from_slice(&[0x41, 0, 0x0b]);
            }
            section(&mut out, 6, &s);
        }

        if !self.funcs.is_empty() {
            let mut s = Vec::new();
            leb(1, &mut s);
            s.extend_from_slice(&[4, b'm', b'a', b'i', b'n']);
            s.push(0x00);
            leb(0, &mut s);
            section(&mut out, 7, &s);
        }

        if !self.table_funcs.is_empty() {
            let mut s = vec![1, 0x00, 0x41, 0x00, 0x0b];
            leb(self.table_funcs.len() as u32, &mut s);
            for f in &self.table_funcs {
                leb(*f, &mut s);
            }
            section(&mut out, 9, &s);
        }

        let mut s = Vec::new();
        leb(self.bodies.len() as u32, &mut s);
        for b in &self.bodies {
            leb(b.len() as u32, &mut s);
            s.extend_from_slice(b);
        }
        section(&mut out, 10, &s);
        out
    }
}
