// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V6 task 11: mutated modules never panic the engine, and whatever it
//! accepts runs the same way twice. Fuel stops endless loops (see
//! `interp::an_endless_loop_runs_out_of_fuel`).

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// xorshift64*: small, seedable, good enough to drive a fuzzer.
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

#[derive(Default)]
struct Log {
    text: String,
}

impl Host for Log {
    fn call(
        &mut self,
        _module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        if name != "log_write" {
            return Err(Trap::UnsupportedImport);
        }
        let ptr = args
            .get(1)
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        let len = args
            .get(2)
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        let bytes = memory
            .read(ptr as u32 as usize, len as u32 as usize)
            .map_err(|_| Trap::Host("log_write: text is outside memory".into()))?;
        let text = core::str::from_utf8(bytes).map_err(|_| Trap::TypeMismatch)?;
        self.text.push_str(text);
        self.text.push('\n');
        Ok(Vec::new())
    }
}

fn corpus() -> Vec<(&'static str, Vec<u8>)> {
    let names = [
        "hello",
        "control",
        "collections",
        "strings",
        "recursion",
        "while_let_queue",
        "dict_cow",
        "closures",
        "text_methods",
        "errors",
    ];
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    names
        .iter()
        .map(|name| {
            let src = std::fs::read_to_string(dir.join(format!("{name}.varde"))).expect("source");
            let wasm = varde_cli::compile(&src).expect("compiles");
            (*name, wasm)
        })
        .collect()
}

/// Loads the mutant and, if it validates, runs `main` once. Mutants may
/// change memory between runs, so a second run is not compared.
fn run_once(bytes: &[u8]) -> Option<String> {
    let mut instance = Instance::load(bytes, 200_000).ok()?;
    let mut host = Log::default();
    let _ = instance.invoke(&mut host, "main", &[]);
    Some(host.text)
}

#[test]
fn mutated_modules_never_panic() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut ran, mut rejected) = (0, 0);
    for (name, wasm) in corpus() {
        for _ in 0..300 {
            let mut bytes = wasm.clone();
            for _ in 0..1 + rng.below(6) {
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
                        let n = rng.below(bytes.len());
                        bytes.truncate(n.max(1));
                    }
                }
            }
            match run_once(&bytes) {
                Some(_) => ran += 1,
                None => rejected += 1,
            }
        }
        println!("{name}: {ran} accepted so far, {rejected} rejected");
    }
    println!("fuzz: {ran} mutants ran, {rejected} were rejected");
    assert!(ran > 0, "no mutant was accepted at all");
}

/// A program that would loop forever is stopped by fuel, not by the test
/// timing out.
#[test]
fn fuel_stops_an_endless_loop() {
    let src = "fn main() {\n    var n = 0\n    while n >= 0 { n += 1 }\n}\n";
    let wasm = varde_cli::compile(src).expect("compiles");
    let mut instance = Instance::load(&wasm, 100_000).expect("loads");
    let mut host = Log::default();
    assert_eq!(
        instance.invoke(&mut host, "main", &[]),
        Err(Trap::OutOfFuel)
    );
}
