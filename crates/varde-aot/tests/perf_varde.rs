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

fn rust_bintrees() -> String {
    struct Node {
        l: Option<Box<Node>>,
        r: Option<Box<Node>>,
    }
    fn lag(d: i64) -> Node {
        let mut n = Node { l: None, r: None };
        if d > 0 {
            n.l = Some(Box::new(lag(d - 1)));
            n.r = Some(Box::new(lag(d - 1)));
        }
        n
    }
    fn sjekk(n: &Node) -> i64 {
        let mut s = 1;
        if let Some(v) = &n.l {
            s += sjekk(v);
        }
        if let Some(h) = &n.r {
            s += sjekk(h);
        }
        s
    }
    let mut sum = 0;
    for _ in 0..std::hint::black_box(20) {
        sum += sjekk(&lag(std::hint::black_box(16)));
    }
    format!("{sum}")
}

#[derive(Clone)]
struct Kropp {
    p: [f64; 3],
    v: [f64; 3],
    m: f64,
}

fn rust_nbody() -> String {
    let mut k = [
        Kropp {
            p: [0.0, 0.0, 0.0],
            v: [0.0, 0.0, 0.0],
            m: 39.47841760435743,
        },
        Kropp {
            p: [4.84, -1.16, -0.10],
            v: [0.606, 2.81, -0.02],
            m: 0.037,
        },
        Kropp {
            p: [8.34, 4.12, -0.4],
            v: [-1.01, 1.82, 0.008],
            m: 0.011,
        },
        Kropp {
            p: [12.89, -15.11, -0.22],
            v: [1.08, 0.868, -0.01],
            m: 0.0017,
        },
        Kropp {
            p: [15.37, -25.9, 0.179],
            v: [0.979, 0.594, -0.034],
            m: 0.002,
        },
    ];
    let dt = 0.01f64;
    for _ in 0..std::hint::black_box(200_000) {
        for i in 0..5 {
            for j in i + 1..5 {
                let dx = k[i].p[0] - k[j].p[0];
                let dy = k[i].p[1] - k[j].p[1];
                let dz = k[i].p[2] - k[j].p[2];
                let d2 = dx * dx + dy * dy + dz * dz;
                let mag = dt / (d2 * d2.sqrt());
                let (mi, mj) = (k[i].m, k[j].m);
                k[i].v[0] -= dx * mj * mag;
                k[i].v[1] -= dy * mj * mag;
                k[i].v[2] -= dz * mj * mag;
                k[j].v[0] += dx * mi * mag;
                k[j].v[1] += dy * mi * mag;
                k[j].v[2] += dz * mi * mag;
            }
        }
        for b in k.iter_mut() {
            for d in 0..3 {
                b.p[d] += dt * b.v[d];
            }
        }
    }
    let mut e = 0.0;
    for i in 0..5 {
        e += 0.5 * k[i].m * (k[i].v[0] * k[i].v[0] + k[i].v[1] * k[i].v[1] + k[i].v[2] * k[i].v[2]);
        for j in i + 1..5 {
            let dx = k[i].p[0] - k[j].p[0];
            let dy = k[i].p[1] - k[j].p[1];
            let dz = k[i].p[2] - k[j].p[2];
            e -= k[i].m * k[j].m / (dx * dx + dy * dy + dz * dz).sqrt();
        }
    }
    format!("{}", (e * 1000000.0) as i64)
}

fn rust_spectral() -> String {
    fn a(i: i64, j: i64) -> f64 {
        1.0 / (((i + j) * (i + j + 1) / 2 + i + 1) as f64)
    }
    fn mult(v: &[f64], n: i64, t: bool) -> Vec<f64> {
        let mut u = Vec::new();
        for i in 0..n {
            let mut s = 0.0;
            for j in 0..n {
                s += if t { a(j, i) } else { a(i, j) } * v[j as usize];
            }
            u.push(s);
        }
        u
    }
    let n = std::hint::black_box(400i64);
    let mut u = vec![1.0f64; n as usize];
    let mut v = vec![0.0f64; n as usize];
    for _ in 0..10 {
        v = mult(&mult(&u, n, false), n, true);
        u = mult(&mult(&v, n, false), n, true);
    }
    let (mut vbv, mut vv) = (0.0, 0.0);
    for i in 0..n as usize {
        vbv += u[i] * v[i];
        vv += v[i] * v[i];
    }
    format!("{}", ((vbv / vv).sqrt() * 1000000.0) as i64)
}

fn rust_dict() -> String {
    let mut d: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    for i in 0..std::hint::black_box(100_000i64) {
        let k = (i * 7919) % 5003;
        *d.entry(k).or_insert(0) += 1;
    }
    let mut sum = 0;
    for k in 0..5003i64 {
        sum += d.get(&k).copied().unwrap_or(0) * k;
    }
    format!("{sum} {}", d.len())
}

fn rust_dispatch() -> String {
    #[derive(Clone, Copy)]
    enum Op {
        Pluss,
        Minus,
        Gange,
        Ingen,
    }
    impl Op {
        fn bruk(self, a: i64, b: i64) -> i64 {
            match self {
                Op::Pluss => a + b,
                Op::Minus => a - b,
                Op::Gange => a * b % 1000,
                Op::Ingen => a,
            }
        }
    }
    let ops = std::hint::black_box([Op::Pluss, Op::Gange, Op::Minus, Op::Ingen]);
    let (mut acc, mut i) = (1i64, 0i64);
    while i < std::hint::black_box(10_000_000) {
        acc = ops[(i % 4) as usize].bruk(acc, i) % 1000003;
        i += 1;
    }
    format!("{acc}")
}

fn rust_strings() -> String {
    let mut s = String::new();
    for i in 0..std::hint::black_box(8_000) {
        s.push_str("ab");
        s.push_str(&format!("{}", i % 10));
    }
    let deler: Vec<&str> = s.split('9').collect();
    let lengder: usize = deler.iter().map(|d| d.len()).sum();
    format!(
        "{} {} {} {}",
        s.len(),
        deler.len(),
        lengder,
        s.contains("ab5ab6")
    )
}

// ---------------------------------------------------------------------------
// The same programs with the overflow checks Varde's `Int` has. Release-mode
// Rust wraps silently, so the plain baselines above do less work than a Varde
// program does by definition; these variants trap (panic) on overflow in the
// same places Varde does, which is the fair comparison for integer-heavy code.

#[cold]
#[inline(never)]
fn overflow() -> ! {
    panic!("overflow")
}

#[inline(always)]
fn ck(v: Option<i64>) -> i64 {
    v.unwrap_or_else(|| overflow())
}

fn fib_checked(n: i64) -> i64 {
    if n < 2 {
        n
    } else {
        ck(fib_checked(ck(n.checked_sub(1))).checked_add(fib_checked(ck(n.checked_sub(2)))))
    }
}

fn rust_fib_checked() -> String {
    format!("{}", fib_checked(std::hint::black_box(32)))
}

fn rust_collatz_checked() -> String {
    let (mut best, mut beste) = (0i64, 0i64);
    for i in 1..=std::hint::black_box(300_000i64) {
        let (mut n, mut steg) = (i, 0i64);
        while n != 1 {
            n = if n % 2 == 0 {
                n / 2
            } else {
                ck(ck(3i64.checked_mul(n)).checked_add(1))
            };
            steg = ck(steg.checked_add(1));
        }
        if steg > best {
            best = steg;
            beste = i;
        }
    }
    format!("{beste} {best}")
}

fn rust_primes_checked() -> String {
    let grense = std::hint::black_box(2_000_000i64);
    let mut sil: Vec<bool> = Vec::new();
    let mut i = 0i64;
    while i <= grense {
        sil.push(true);
        i = ck(i.checked_add(1));
    }
    let mut antall = 0i64;
    let mut p = 2i64;
    while p <= grense {
        if sil[p as usize] {
            antall = ck(antall.checked_add(1));
            let mut m = ck(p.checked_mul(p));
            while m <= grense {
                sil[m as usize] = false;
                m = ck(m.checked_add(p));
            }
        }
        p = ck(p.checked_add(1));
    }
    format!("{antall}")
}

fn rust_spectral_checked() -> String {
    fn a(i: i64, j: i64) -> f64 {
        let s = ck(i.checked_add(j));
        let m = ck(s.checked_mul(ck(s.checked_add(1)))) / 2;
        let t = ck(ck(m.checked_add(i)).checked_add(1));
        1.0 / (t as f64)
    }
    fn mult(v: &[f64], n: i64, t: bool) -> Vec<f64> {
        let mut u = Vec::new();
        let mut i = 0i64;
        while i < n {
            let mut s = 0.0;
            let mut j = 0i64;
            while j < n {
                s += if t { a(j, i) } else { a(i, j) } * v[j as usize];
                j = ck(j.checked_add(1));
            }
            u.push(s);
            i = ck(i.checked_add(1));
        }
        u
    }
    let n = std::hint::black_box(400i64);
    let mut u = vec![1.0f64; n as usize];
    let mut v = vec![0.0f64; n as usize];
    for _ in 0..10 {
        v = mult(&mult(&u, n, false), n, true);
        u = mult(&mult(&v, n, false), n, true);
    }
    let (mut vbv, mut vv) = (0.0, 0.0);
    for i in 0..n as usize {
        vbv += u[i] * v[i];
        vv += v[i] * v[i];
    }
    format!("{}", ((vbv / vv).sqrt() * 1000000.0) as i64)
}

fn rust_dispatch_checked() -> String {
    #[derive(Clone, Copy)]
    enum Op {
        Pluss,
        Minus,
        Gange,
        Ingen,
    }
    impl Op {
        fn bruk(self, a: i64, b: i64) -> i64 {
            match self {
                Op::Pluss => ck(a.checked_add(b)),
                Op::Minus => ck(a.checked_sub(b)),
                Op::Gange => ck(a.checked_mul(b)) % 1000,
                Op::Ingen => a,
            }
        }
    }
    let ops = std::hint::black_box([Op::Pluss, Op::Gange, Op::Minus, Op::Ingen]);
    let (mut acc, mut i) = (1i64, 0i64);
    while i < std::hint::black_box(10_000_000) {
        acc = ops[(i % 4) as usize].bruk(acc, i) % 1000003;
        i = ck(i.checked_add(1));
    }
    format!("{acc}")
}

fn rust_dict_checked() -> String {
    let mut d: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    for i in 0..std::hint::black_box(100_000i64) {
        let k = ck(i.checked_mul(7919)) % 5003;
        let e = d.entry(k).or_insert(0);
        *e = ck(e.checked_add(1));
    }
    let mut sum = 0i64;
    for k in 0..5003i64 {
        sum = ck(sum.checked_add(ck(d.get(&k).copied().unwrap_or(0).checked_mul(k))));
    }
    format!("{sum} {}", d.len())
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
    // The plain baseline and, where integer overflow checks matter, one with them.
    let programs: [(&str, Rust, Option<Rust>); 10] = [
        ("fib", rust_fib, Some(rust_fib_checked)),
        ("collatz", rust_collatz, Some(rust_collatz_checked)),
        ("primes", rust_primes, Some(rust_primes_checked)),
        ("mandelbrot", rust_mandelbrot, None),
        ("bintrees", rust_bintrees, None),
        ("nbody", rust_nbody, None),
        ("spectral", rust_spectral, Some(rust_spectral_checked)),
        ("dict", rust_dict, Some(rust_dict_checked)),
        ("dispatch", rust_dispatch, Some(rust_dispatch_checked)),
        ("strings", rust_strings, None),
    ];
    let only = std::env::var("PERF_ONLY").ok();
    let mut rows: Vec<(&str, Duration, Duration, Option<Duration>)> = Vec::new();
    for (name, rust, checked) in programs {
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
        // `PERF_PROFILE=<runs>`: run the program that often and print where
        // each function starts, for `valgrind --tool=callgrind --smc-check=all`
        // (functions show up there by address; `callgrind_annotate`).
        if let Some(runs) = std::env::var("PERF_PROFILE")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
        {
            for (i, at) in program.native.code.internal.iter().enumerate() {
                if let Some(at) = at {
                    eprintln!("FUNC {i} {:#x}", program.native.exec.code(*at));
                }
            }
            for _ in 0..runs {
                std::hint::black_box(program.run());
            }
            continue;
        }
        let (a, r) = compare(
            || {
                std::hint::black_box(program.run());
            },
            || {
                std::hint::black_box(rust());
            },
            5,
        );
        // The same program against the checked baseline (it must print the same line).
        let c = checked.map(|checked| {
            assert_eq!(
                format!("{}\n", checked()),
                expected,
                "{name}: checked differs"
            );
            compare(
                || {
                    std::hint::black_box(program.run());
                },
                || {
                    std::hint::black_box(checked());
                },
                5,
            )
            .1
        });
        rows.push((name, a, r, c));
    }
    println!(
        "{:<12} {:>12} {:>12} {:>7} {:>12} {:>9}",
        "program", "Varde AOT", "Rust", "ratio", "Rust checked", "vs checked"
    );
    for (name, a, r, c) in rows {
        let checked = c.map_or(("-".to_string(), "-".to_string()), |c| {
            (
                format!("{c:.2?}"),
                format!("{:.2}", a.as_secs_f64() / c.as_secs_f64()),
            )
        });
        println!(
            "{name:<12} {a:>12.2?} {r:>12.2?} {:>7.2} {:>12} {:>9}",
            a.as_secs_f64() / r.as_secs_f64(),
            checked.0,
            checked.1
        );
    }
}
