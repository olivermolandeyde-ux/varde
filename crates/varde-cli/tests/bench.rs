// SPDX-License-Identifier: Apache-2.0
//! Compile-speed benchmark for goal 6: 100 000 lines in under 5 s.
//! Ignored by default; `just bench` runs it in release mode.

use std::fmt::Write;
use std::time::Instant;

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn compile_100k_lines() {
    let mut src = String::from("fn main() {\n");
    for i in 0..10_000 {
        writeln!(src, "    f{i}()").unwrap();
    }
    src.push_str("}\n");
    for i in 0..10_000 {
        // 9 lines per function, so with the calls above this is 100 002 lines.
        writeln!(src, "fn f{i}() {{").unwrap();
        for line in 0..7 {
            writeln!(src, "    print(\"funksjon {i} linje {line} æøå\")").unwrap();
        }
        src.push_str("}\n");
    }
    let lines = src.lines().count();
    assert!(lines >= 100_000);

    let start = Instant::now();
    let wasm = varde_cli::compile(&src).unwrap();
    let elapsed = start.elapsed();
    println!(
        "bench: compiled {lines} lines to {} bytes in {elapsed:.2?}",
        wasm.len()
    );
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}
