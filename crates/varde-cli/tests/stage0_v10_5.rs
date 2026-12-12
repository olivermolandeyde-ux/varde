// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Stage0 probes for V10.5.0 (`docs/milestones/v10.5.md`, step 5.0).
//!
//! The backend in Varde does what the earlier stages never did: 64-bit
//! integer encodings (LEB128 of `i64::MIN`, `u64::MAX`), the bits of floats
//! (D122), an IR tree built through a stack of open blocks (D123), a large
//! `match` from operations to opcodes, and a module of many bytes. These
//! probes measure what stage0 does with that before the backend is built
//! on it. Expected logs come from Python or from counting, not from stage0.

use std::path::{Path, PathBuf};

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// Enough for the largest cost probe (a few million operations).
const PROBE_FUEL: u64 = 20_000_000_000;

fn compile(name: &str, src: &str) -> Vec<u8> {
    varde_cli::compile(src).unwrap_or_else(|errors| {
        panic!(
            "{name} does not compile:\n{}",
            errors
                .iter()
                .map(|d| d.render(name, src))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })
}

/// Every program in `tests/stage0_v10_5/`. `every_probe_file_is_run` keeps
/// this list and the directory in step.
const PROBES: &[&str] = &["float_bits", "int_bits", "ir_tree", "long_match"];

fn probe_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/stage0_v10_5")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Runs `tests/stage0_v10_5/<stem>.varde` and compares its log with
/// `<stem>.expected`; every object must be freed (`live == 0`).
fn probe(stem: &str) {
    assert!(PROBES.contains(&stem), "{stem} is missing from PROBES");
    let path = probe_dir().join(format!("{stem}.varde"));
    let src = read(&path);
    let expected = read(&path.with_extension("expected"));
    let wasm = compile(stem, &src);
    let (log, result) = varde_host_mock::run_logged(&wasm, PROBE_FUEL);
    match result {
        Ok(output) => {
            assert_eq!(output.log, expected, "{stem}: log differs");
            assert_eq!(output.live, Some(0), "{stem}: objects alive after main");
        }
        Err(e) => panic!("{stem} failed: {e}\nlog so far:\n{log}"),
    }
}

#[test]
fn every_probe_file_is_run() {
    let mut on_disk = Vec::new();
    for entry in std::fs::read_dir(probe_dir()).expect("tests/stage0_v10_5 exists") {
        let path = entry.expect("entry").path();
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        match path.extension().and_then(|e| e.to_str()) {
            Some("varde") => on_disk.push(stem),
            Some("expected") => assert!(
                path.with_extension("varde").exists(),
                "{} has no program",
                path.display()
            ),
            _ => panic!("unexpected file in tests/stage0_v10_5: {}", path.display()),
        }
    }
    on_disk.sort();
    let mut listed: Vec<String> = PROBES.iter().map(|s| s.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "tests/stage0_v10_5 and PROBES differ");
}

/// Shifts, masks, wrapping and LEB128 at the 64-bit edges.
#[test]
fn stage0_int_bits() {
    probe("int_bits");
}

/// D122: float bits both ways, exact, with zeros, subnormals, the largest
/// value, infinities, NaN, `Int` to `Float` and rounding through `Float32`.
#[test]
fn stage0_float_bits() {
    probe("float_bits");
}

/// D123: a recursive IR enum built through a block stack in a class.
#[test]
fn stage0_ir_tree() {
    probe("ir_tree");
}

/// A `match` over 80 cases without payload.
#[test]
fn stage0_long_match() {
    probe("long_match");
}

#[derive(Default)]
struct LogHost {
    log: String,
}

impl Host for LogHost {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        if module != varde_rt::HOST_MODULE || name != varde_rt::LOG_WRITE {
            return Err(Trap::UnsupportedImport);
        }
        let arg = |i: usize| {
            args.get(i)
                .and_then(|v| v.as_i32())
                .ok_or(Trap::TypeMismatch)
        };
        let (ptr, len) = (arg(1)? as u32 as usize, arg(2)? as u32 as usize);
        let bytes = memory.read(ptr, len)?;
        self.log.push_str(&String::from_utf8_lossy(bytes));
        self.log.push('\n');
        Ok(Vec::new())
    }
}

/// Instructions `main` executes (the engine's fuel), with its log.
fn fuel_used(name: &str, src: &str) -> (u64, String) {
    let wasm = compile(name, src);
    let mut instance = Instance::load(&wasm, PROBE_FUEL)
        .unwrap_or_else(|e| panic!("{name}: the module does not load: {e:?}"));
    let before = instance.fuel();
    let mut host = LogHost::default();
    instance
        .invoke(&mut host, varde_rt::ENTRY, &[])
        .unwrap_or_else(|t| panic!("{name}: trap {t:?}\n{}", host.log));
    (before - instance.fuel(), host.log)
}

/// Fuel per unit: the program at `n` units minus the program at 0, divided
/// by `n`. The log must be `expect(n)`.
fn per_unit(name: &str, program: &str, n: usize, expect: impl Fn(usize) -> String) -> f64 {
    let src = |k: usize| program.replace("SIZE", &k.to_string());
    let (with, log) = fuel_used(name, &src(n));
    assert_eq!(log, expect(n), "{name}: log at {n}");
    let (without, log0) = fuel_used(name, &src(0));
    assert_eq!(log0, expect(0), "{name}: log at 0");
    (with - without) as f64 / n as f64
}

/// Prints the cost per unit at two sizes and returns the ratio large/small.
fn ratio(
    name: &str,
    program: &str,
    small: usize,
    large: usize,
    expect: impl Fn(usize) -> String + Copy,
) -> f64 {
    let a = per_unit(name, program, small, expect);
    let b = per_unit(name, program, large, expect);
    let r = b / a;
    println!("{name}: {a:.0} instructions per unit at {small}, {b:.0} at {large} (ratio {r:.2})");
    r
}

/// The IR builder of `ir_tree.varde` at `SIZE` groups of two instructions
/// in three nested blocks.
const BUILD: &str = "enum Instr {
    nop
    i64c(Int)
    call(Int)
    block(Int, [Instr])
}

class Builder {
    var stack: [[Instr]] = [[]]

    mut fn emit(i: Instr) {
        let n = self.stack.antall - 1
        self.stack[n].leggTil(i)
    }

    mut fn open() {
        self.stack.leggTil([])
    }

    mut fn close() -> [Instr] {
        self.stack.fjernSiste() ?? []
    }
}

fn main() {
    let b = Builder()
    var i = 0
    while i < SIZE {
        b.open()
        b.open()
        b.open()
        b.emit(i: Instr.i64c(i))
        b.emit(i: Instr.call(i))
        let x = b.close()
        b.emit(i: Instr.block(0, x))
        let y = b.close()
        b.emit(i: Instr.block(0, y))
        let z = b.close()
        b.emit(i: Instr.block(0, z))
        i += 1
    }
    print(\"\\(b.close().antall)\")
}
";

/// Building the IR costs the same per instruction at 1 000 and 20 000
/// groups: emitting into the open block does not copy the blocks.
#[test]
fn stage0_ir_builder_cost_is_linear() {
    let r = ratio("ir_builder", BUILD, 1_000, 20_000, |n| format!("{n}\n"));
    assert!(
        r < 1.3,
        "building the IR grows faster than linear: ratio {r:.2}"
    );
}

/// The encoder's output: bytes appended to a list in a class, then copied
/// into a section with one more byte, then summed.
const BYTES: &str = "class Out {
    var bytes: [UInt8] = []
}

fn section(body: [UInt8]) -> [UInt8] {
    var s: [UInt8] = []
    s.leggTil(UInt8(1))
    for b in body {
        s.leggTil(b)
    }
    s
}

fn main() {
    let o = Out()
    var i = 0
    while i < SIZE {
        o.bytes.leggTil(UInt8(i & 255))
        i += 1
    }
    let s = section(body: o.bytes)
    var sum = 0
    for b in s {
        sum += Int(b)
    }
    print(\"\\(s.antall) \\(sum)\")
}
";

/// Appending, copying and reading bytes cost the same per byte at 10 000
/// and 1 000 000 bytes (a module of the compiler's size is about 1 MB).
#[test]
fn stage0_byte_output_cost_is_linear() {
    let expect = |n: usize| {
        let sum: usize = 1 + (0..n).map(|i| i & 255).sum::<usize>();
        format!("{} {sum}\n", n + 1)
    };
    let r = ratio("byte_output", BYTES, 10_000, 1_000_000, expect);
    assert!(
        r < 1.3,
        "byte output grows faster than linear: ratio {r:.2}"
    );
}
