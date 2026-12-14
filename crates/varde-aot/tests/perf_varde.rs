// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V11-ytelse P0: whole Varde programs, compiled by the Varde compiler and the
//! AOT backend, against the same algorithm in Rust (`-O`), natively on x86-64.
//! Each program prints one line; the test first checks that Rust computes the
//! same line, then times both. Run with `just perf` (release mode).

#[path = "support/kernels.rs"]
mod kernels;
#[path = "support/native_module.rs"]
mod native_module;
#[path = "support/x86_native.rs"]
mod x86_native;

use std::time::Duration;

use kernels::compare;

fn fib(n: i64) -> i64 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn rust_fib() -> String {
    format!("{}", fib(std::hint::black_box(32)))
}

fn rust_collatz() -> String {
    let (mut best, mut beste) = (0i64, 0i64);
    for i in 1..=std::hint::black_box(300_000i64) {
        let (mut n, mut steg) = (i, 0i64);
        while n != 1 {
            n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 };
            steg += 1;
        }
        if steg > best {
            best = steg;
            beste = i;
        }
    }
    format!("{beste} {best}")
}

fn rust_primes() -> String {
    let grense = std::hint::black_box(2_000_000usize);
    let mut sil: Vec<bool> = Vec::new();
    #[allow(clippy::same_item_push)] // the Varde program grows its array the same way
    for _ in 0..=grense {
        sil.push(true);
    }
    let mut antall = 0;
    let mut p = 2;
    while p <= grense {
        if sil[p] {
            antall += 1;
            let mut m = p * p;
            while m <= grense {
                sil[m] = false;
                m += p;
            }
        }
        p += 1;
    }
    format!("{antall}")
}

fn rust_mandelbrot() -> String {
    let n = std::hint::black_box(300i64);
    let mut inne = 0;
    for y in 0..n {
        for x in 0..n {
            let cr = 2.0 * (x as f64) / (n as f64) - 1.5;
            let ci = 2.0 * (y as f64) / (n as f64) - 1.0;
            let (mut zr, mut zi, mut k) = (0.0f64, 0.0f64, 0);
            while k < 50 && zr * zr + zi * zi <= 4.0 {
                let t = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = t;
                k += 1;
            }
            if k == 50 {
                inne += 1;
            }
        }
    }
    format!("{inne}")
}

fn source(name: &str) -> String {
    let path = format!("{}/tests/perf/{name}.varde", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
#[ignore = "timing, run with `just perf`"]
fn varde_programs_against_rust_on_x86() {
    if cfg!(not(target_arch = "x86_64")) {
        eprintln!("skipping: x86-64 only");
        return;
    }
    if cfg!(debug_assertions) {
        eprintln!("skipping: run with --release");
        return;
    }
    // A deep recursion needs more stack than a test thread has.
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

fn run() {
    type Rust = fn() -> String;
    let programs: [(&str, Rust); 4] = [
        ("fib", rust_fib),
        ("collatz", rust_collatz),
        ("primes", rust_primes),
        ("mandelbrot", rust_mandelbrot),
    ];
    let only = std::env::var("PERF_ONLY").ok();
    let mut rows: Vec<(&str, Duration, Duration)> = Vec::new();
    for (name, rust) in programs {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let wasm = varde_cli::compile(&source(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        if let Ok(dir) = std::env::var("PERF_DUMP_DIR") {
            std::fs::write(format!("{dir}/{name}.wasm"), &wasm).expect("dump");
        }
        let mut program = native_module::Program::new(&wasm);
        if let Ok(dir) = std::env::var("PERF_DUMP_DIR") {
            std::fs::write(format!("{dir}/{name}.ir"), native_module::ir_text(&wasm))
                .expect("dump");
            std::fs::write(format!("{dir}/{name}.bin"), &program.native.code.text).expect("dump");
        }
        let expected = format!("{}\n", rust());
        assert_eq!(program.run(), expected, "{name}: the output differs");
        let (a, r) = compare(
            || {
                std::hint::black_box(program.run());
            },
            || {
                std::hint::black_box(rust());
            },
            5,
        );
        rows.push((name, a, r));
    }
    println!(
        "{:<12} {:>12} {:>12} {:>7}",
        "program", "Varde AOT", "Rust", "ratio"
    );
    for (name, a, r) in rows {
        println!(
            "{name:<12} {a:>12.2?} {r:>12.2?} {:>7.2}",
            a.as_secs_f64() / r.as_secs_f64()
        );
    }
}
