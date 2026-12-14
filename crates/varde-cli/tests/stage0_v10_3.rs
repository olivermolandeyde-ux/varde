// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Stage0 probes for V10.3.0 (`docs/milestones/v10.3.md`, sections 2.4 and 11).
//!
//! Each program in `tests/stage0/` is compiled by stage0 and run on
//! `varde-wasm` through the mock host, and its log is compared with the
//! `.expected` file beside it. A program that starts with a line
//! `// expect-trap: <text>` must trap with a message containing `<text>`,
//! after logging exactly the `.expected` text. Programs that finish must free
//! every object (`live == 0`).
//!
//! The probes record what the Varde parser relies on in stage0 (B1–B12
//! confirmed, A1–A12 assumed in the plan). The limit probes (call depth,
//! recursive release, closure frames) and the `known_gap` probes describe
//! today's stage0 exactly; they change only together with a D decision.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// The same budget the V10.2 lexer differential uses; the probes are small,
/// but some build 100 000-element arrays.
const PROBE_FUEL: u64 = 20_000_000_000;

/// Every program in `tests/stage0/`. `every_probe_file_is_run` keeps this
/// list and the directory in step.
const PROBES: &[&str] = &[
    "arena_drop_is_flat",
    "array_append_pop_clear",
    "array_drop_is_a_loop",
    "array_of_self",
    "call_depth_limit_ok",
    "call_depth_limit_trap",
    "catch_extracts_struct_error",
    "class_field_mutation",
    "closure_call_frames_ok",
    "closure_call_frames_trap",
    "closure_mutates_self_with_defer",
    "float_parse_is_exact",
    "float_to_uint64_is_numeric",
    "optional_payloads_and_coalesce",
    "recursive_drop_limit_ok",
    "recursive_drop_limit_trap",
    "recursive_enum_and_match",
    "string_match_many_arms",
    "throws_try_defer_in_class_methods",
    "typed_ids_and_nested_payloads",
    "uint64_full_range",
    "uint64_parse_full_range",
    "uint64_prints_full_range",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn probe_dir() -> PathBuf {
    root().join("tests/stage0")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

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

/// Runs `tests/stage0/<stem>.varde` and checks it against `<stem>.expected`.
fn probe(stem: &str) {
    assert!(PROBES.contains(&stem), "{stem} is missing from PROBES");
    let path = probe_dir().join(format!("{stem}.varde"));
    let src = read(&path);
    let expected = read(&path.with_extension("expected"));
    let trap = src
        .lines()
        .find_map(|line| line.strip_prefix("// expect-trap: "))
        .map(str::to_string);
    let wasm = compile(stem, &src);
    let (log_before_trap, result) = varde_host_mock::run_logged(&wasm, PROBE_FUEL);
    match (trap, result) {
        (None, Ok(output)) => {
            assert_eq!(output.log, expected, "{stem}: log differs");
            assert_eq!(output.live, Some(0), "{stem}: objects alive after main");
        }
        (None, Err(e)) => panic!("{stem} failed: {e}\nlog so far:\n{log_before_trap}"),
        (Some(t), Ok(output)) => {
            panic!(
                "{stem} should trap with {t:?}, but finished:\n{}",
                output.log
            )
        }
        (Some(t), Err(e)) => {
            assert!(
                e.contains(&t),
                "{stem}: expected a trap with {t:?}, got {e:?}"
            );
            assert_eq!(
                log_before_trap, expected,
                "{stem}: log before the trap differs"
            );
        }
    }
}

/// A host with only the log, so a test can read the instance's fuel.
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

static NEXT: AtomicU32 = AtomicU32::new(0);

fn temp_package(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "varde-stage0-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("temp package");
    dir
}

#[test]
fn every_probe_file_is_run() {
    let mut on_disk = Vec::new();
    for entry in std::fs::read_dir(probe_dir()).expect("tests/stage0 exists") {
        let path = entry.expect("entry").path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        match ext {
            "varde" => {
                assert!(
                    path.with_extension("expected").exists(),
                    "{stem}.varde has no .expected file"
                );
                let src = read(&path);
                assert!(
                    src.starts_with("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n"),
                    "{stem}.varde has no SPDX line"
                );
                on_disk.push(stem);
            }
            "expected" => assert!(
                path.with_extension("varde").exists(),
                "{stem}.expected has no program"
            ),
            _ => panic!("unexpected file in tests/stage0: {}", path.display()),
        }
    }
    on_disk.sort();
    let listed: Vec<String> = PROBES.iter().map(|s| s.to_string()).collect();
    assert_eq!(on_disk, listed, "tests/stage0 and PROBES differ");
}

// ---- B: confirmed during planning ----

#[test]
fn stage0_recursive_enum_and_match() {
    probe("recursive_enum_and_match");
}

#[test]
fn stage0_array_of_self() {
    probe("array_of_self");
}

#[test]
fn stage0_throws_try_defer_in_class_methods() {
    probe("throws_try_defer_in_class_methods");
}

#[test]
fn stage0_optional_payloads_and_coalesce() {
    probe("optional_payloads_and_coalesce");
}

#[test]
fn stage0_call_depth_limit() {
    probe("call_depth_limit_ok");
    probe("call_depth_limit_trap");
}

#[test]
fn stage0_recursive_drop_limit() {
    probe("recursive_drop_limit_ok");
    probe("recursive_drop_limit_trap");
}

#[test]
fn stage0_float_parse_is_exact() {
    probe("float_parse_is_exact");
}

#[test]
fn stage0_uint64_parse_full_range() {
    probe("uint64_parse_full_range");
}

/// B9: the only way from `Float` to `UInt64` is the numeric conversion, and
/// the prelude declares no method on `Float`, `Float32` or `UInt64` that
/// converts between a float and its bits (`somInt` is numeric too).
#[test]
fn stage0_has_no_float_bit_conversion() {
    probe("float_to_uint64_is_numeric");
    let prelude = read(&root().join("std/prelude.varde"));
    let (file, errors) = varde_syntax::parse_all(&prelude);
    assert!(errors.is_empty(), "the prelude does not parse: {errors:?}");
    let floaty = ["Float", "Float32", "UInt64"];
    let mut methods = Vec::new();
    for item in &file.items {
        let (name, members) = match &item.kind {
            varde_syntax::ItemKind::Type(t) => (t.name.name.clone(), &t.members),
            varde_syntax::ItemKind::Extend(e) => match &e.target.kind {
                varde_syntax::TypeExpr::Named { path, .. } => (
                    path.last().map(|i| i.name.clone()).unwrap_or_default(),
                    &e.members,
                ),
                _ => continue,
            },
            _ => continue,
        };
        if !floaty.contains(&name.as_str()) {
            continue;
        }
        for member in members {
            if let varde_syntax::MemberKind::Fn(f) = &member.kind {
                methods.push(format!("{name}.{}", f.name.name));
            }
        }
    }
    methods.sort();
    assert_eq!(
        methods,
        ["Float.avrundet", "Float.somInt", "Float.sqrt"],
        "the float/UInt64 methods in the prelude changed; if one converts bits, B9 and D88 must be revisited"
    );
}

/// B10 (closed by D145): a `Dictionary` with `Int` or `String` keys has a
/// hash index, so a lookup costs about the same with four times the entries
/// (it used to cost more than twice as much: a linear search).
#[test]
fn stage0_dictionary_lookup_is_hashed() {
    let program = |size: usize| {
        format!(
            "fn main() {{\n    var d: [String: Int] = [:]\n    var i = 0\n    while i < {size} {{\n        d[\"k\\(i)\"] = i\n        i += 1\n    }}\n    var sum = 0\n    var j = 0\n    while j < 400 {{\n        sum += d[\"k\\(j % {size})\"] ?? 0\n        j += 1\n    }}\n    print(\"\\(sum)\")\n}}\n"
        )
    };
    let lookups = |size: usize| {
        let (with_lookups, log) = fuel_used("dict", &program(size));
        let base = program(size).replace("while j < 400", "while j < 0");
        let (without, _) = fuel_used("dict-base", &base);
        (with_lookups - without, log)
    };
    let (small, small_log) = lookups(100);
    let (large, large_log) = lookups(400);
    assert_eq!(
        small_log,
        format!("{}\n", (0..400).map(|j| j % 100).sum::<usize>())
    );
    assert_eq!(large_log, format!("{}\n", (0..400).sum::<usize>()));
    let ratio = large as f64 / small as f64;
    println!(
        "dictionary: 400 lookups cost {small} (100 entries) and {large} (400 entries), ratio {ratio:.2}"
    );
    assert!(
        ratio < 1.5,
        "lookups grow with the dictionary again (ratio {ratio:.2})"
    );
}

/// V11.6 (D160): a dictionary with a struct key has a hash index too, so a
/// lookup costs about the same with four times the entries.
#[test]
fn stage0_dictionary_with_struct_keys_is_hashed() {
    let program = |size: usize, lookups: usize| {
        format!(
            "struct P: Hashable {{\n    let a: Int\n    let b: Int\n}}\nfn main() {{\n    var d: [P: Int] = [:]\n    var i = 0\n    while i < {size} {{\n        d[P(a: i, b: i % 7)] = i\n        i += 1\n    }}\n    var sum = 0\n    var j = 0\n    while j < {lookups} {{\n        sum += d[P(a: j % {size}, b: (j % {size}) % 7)] ?? 0\n        j += 1\n    }}\n    print(\"\\(sum)\")\n}}\n"
        )
    };
    let lookups = |size: usize| {
        let (with, log) = fuel_used("dict-struct", &program(size, 400));
        let (without, _) = fuel_used("dict-struct-base", &program(size, 0));
        (with - without, log)
    };
    let (small, small_log) = lookups(100);
    let (large, large_log) = lookups(400);
    assert_eq!(
        small_log,
        format!("{}\n", (0..400).map(|j| j % 100).sum::<usize>())
    );
    assert_eq!(large_log, format!("{}\n", (0..400).sum::<usize>()));
    let ratio = large as f64 / small as f64;
    println!("struct-key dictionary: ratio {ratio:.2}");
    assert!(
        ratio < 1.5,
        "lookups grow with the dictionary again (ratio {ratio:.2})"
    );
}

/// V11.6 (D160): `sortert()` is O(n log n): four times the elements cost
/// well under sixteen times as much (insertion sort was quadratic).
#[test]
fn stage0_sort_is_not_quadratic() {
    let program = |size: usize, sort: bool| {
        format!(
            "fn main() {{\n    var xs: [Int] = []\n    var s = 12345\n    var i = 0\n    while i < {size} {{\n        s = (s * 1103515245 + 12345) % 2147483648\n        xs.leggTil(s % 100000)\n        i += 1\n    }}\n    let ys = {}\n    print(\"\\(ys[0]) \\(ys[{size} - 1])\")\n}}\n",
            if sort { "xs.sortert()" } else { "xs" }
        )
    };
    let cost = |size: usize| {
        let (with, log) = fuel_used("sort", &program(size, true));
        let (without, _) = fuel_used("sort-base", &program(size, false));
        (with - without, log)
    };
    let (small, _) = cost(500);
    let (large, log) = cost(2000);
    assert!(
        log.starts_with("0 ") || log.split(' ').count() == 2,
        "{log}"
    );
    let ratio = large as f64 / small as f64;
    println!("sort: 500 elements cost {small}, 2000 cost {large}, ratio {ratio:.2}");
    assert!(
        ratio < 7.0,
        "sorting grows quadratically (ratio {ratio:.2})"
    );
}

#[test]
fn stage0_array_append_pop_clear() {
    probe("array_append_pop_clear");
}

/// V10.3.1 (§11.2): built-in array methods on a class field keep their
/// meaning (the output is the same as before the in-place change) and leak
/// nothing.
#[test]
fn stage0_class_field_mutation() {
    probe("class_field_mutation");
}

/// V10.3.1 (§11.2): `self.xs.leggTil(x)` and `self.xs.fjernSiste()` on a
/// field of a class are amortised O(1). Before V10.3.1 the field kept a
/// second reference during the call, so every call copied the array: 2 000
/// appends used up 100 million instructions, and the AST dumper's explicit
/// stack was quadratic.
#[test]
fn stage0_class_field_append_is_amortized() {
    let program = |n: usize| {
        format!(
            "class B {{\n    var xs: [Int] = []\n\n    fn fyll(n: Int) {{\n        var i = 0\n        while i < n {{\n            self.xs.leggTil(i)\n            i += 1\n        }}\n    }}\n\n    fn tøm() -> Int {{\n        var sum = 0\n        while let x = self.xs.fjernSiste() {{\n            sum += x\n        }}\n        sum\n    }}\n}}\n\nfn main() {{\n    let b = B()\n    b.fyll(n: {n})\n    print(\"\\(b.xs.antall) \\(b.tøm())\")\n}}\n"
        )
    };
    let (small, small_log) = fuel_used("field_append", &program(20_000));
    let (large, large_log) = fuel_used("field_append", &program(40_000));
    assert_eq!(small_log, "20000 199990000\n");
    assert_eq!(large_log, "40000 799980000\n");
    let ratio = large as f64 / small as f64;
    println!("class field: 20 000 cost {small}, 40 000 cost {large}, ratio {ratio:.2}");
    assert!(
        ratio < 2.5,
        "appending to a class field is not amortised O(1): ratio {ratio:.2}"
    );
}

/// B12: stage0 compiles `compiler/` as one package of several files, with a
/// small driver that calls the V10.2 lexer.
#[test]
fn stage0_compiles_compiler_package() {
    let package = temp_package("compiler");
    let mut files = 0;
    for entry in std::fs::read_dir(root().join("compiler")).expect("compiler/") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "varde") {
            std::fs::copy(&path, package.join(path.file_name().unwrap())).expect("copy");
            files += 1;
        }
    }
    assert!(files >= 4, "compiler/ has only {files} files");
    std::fs::write(
        package.join("main.varde"),
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    let lexed = lex(\"let x = 1\")\n    print(\"\\(lexed.tokens.antall) \\(lexed.errors.antall)\")\n}\n",
    )
    .expect("driver");
    let wasm = varde_cli::package::compile(&package, None)
        .unwrap_or_else(|e| panic!("compiler/ does not compile:\n{}", e.join("\n")));
    let output = varde_host_mock::run_with_fuel(&wasm, PROBE_FUEL).expect("the driver runs");
    // `let`, `x`, `=`, `1` and the end token.
    assert_eq!(output.log, "5 0\n");
    let _ = std::fs::remove_dir_all(&package);
}

// ---- A: assumed in the plan, confirmed here ----

#[test]
fn stage0_array_drop_is_a_loop() {
    probe("array_drop_is_a_loop");
}

#[test]
fn stage0_arena_drop_is_flat() {
    probe("arena_drop_is_flat");
}

#[test]
fn stage0_uint64_full_range() {
    probe("uint64_full_range");
}

#[test]
fn stage0_uint64_prints_full_range() {
    probe("uint64_prints_full_range");
}

#[test]
fn stage0_typed_ids_and_nested_payloads() {
    probe("typed_ids_and_nested_payloads");
}

#[test]
fn stage0_string_match_many_arms() {
    probe("string_match_many_arms");
}

#[test]
fn stage0_closure_mutates_self_with_defer() {
    probe("closure_mutates_self_with_defer");
}

#[test]
fn stage0_closure_call_frames() {
    probe("closure_call_frames_ok");
    probe("closure_call_frames_trap");
}

#[test]
fn stage0_catch_extracts_struct_error() {
    probe("catch_extracts_struct_error");
}

/// A9: a package the size the parser will have (12 files, over 6 000 lines,
/// classes, enums with payloads, generic throwing helpers) compiles.
#[test]
fn stage0_compiles_large_package() {
    let package = temp_package("large");
    let mut lines = 0;
    for file in 0..12 {
        let mut src = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n");
        src.push_str(&format!(
            "enum Slag{file} {{\n    tall(Int)\n    navn(String)\n    par(a: Int, b: Int?)\n    tom\n}}\n\n"
        ));
        src.push_str(&format!(
            "class Del{file} {{\n    var n: Int = 0\n    var logg: [String] = []\n\n    fn inni<T>(f: () throws -> T) throws -> T {{\n        n += 1\n        defer {{ n -= 1 }}\n        return try f()\n    }}\n"
        ));
        for f in 0..40 {
            src.push_str(&format!(
                "\n    fn steg{f}(x: Int, s: Slag{file}) throws -> Int {{\n        let y = try inni {{\n            match s {{\n                .tall(t) => t + x\n                .navn(m) => m.antall + {f}\n                .par(a, b) => a + (b ?? x)\n                .tom => {f}\n            }}\n        }}\n        if y > 1000000 {{\n            logg.leggTil(\"stor \\(y)\")\n        }}\n        return y * 2 - x\n    }}\n"
            ));
        }
        src.push_str("}\n\n");
        src.push_str(&format!(
            "fn kjør{file}() -> Int {{\n    let d = Del{file}()\n    var sum = 0\n    do {{\n"
        ));
        for f in 0..40 {
            src.push_str(&format!(
                "        sum += try d.steg{f}(x: {f}, s: Slag{file}.par(a: {file}, b: nil))\n"
            ));
        }
        src.push_str("    } catch {\n        sum = -1\n    }\n    sum\n}\n");
        lines += src.lines().count();
        std::fs::write(package.join(format!("del{file}.varde")), src).expect("write");
    }
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    var sum = 0\n",
    );
    for file in 0..12 {
        main.push_str(&format!("    sum += kjør{file}()\n"));
    }
    main.push_str("    print(\"\\(sum)\")\n}\n");
    std::fs::write(package.join("main.varde"), main).expect("write");
    assert!(
        lines >= 6000,
        "the generated package has only {lines} lines"
    );
    let started = Instant::now();
    let wasm = varde_cli::package::compile(&package, None)
        .unwrap_or_else(|e| panic!("the large package does not compile:\n{}", e.join("\n")));
    let compile_time = started.elapsed();
    let output = varde_host_mock::run_with_fuel(&wasm, PROBE_FUEL).expect("the package runs");
    // steg f with x = f and s = .par(a: file, b: nil): y = file + f, result 2y - f.
    let expected: i64 = (0..12i64)
        .map(|file| (0..40i64).map(|f| 2 * (file + f) - f).sum::<i64>())
        .sum();
    assert_eq!(output.log, format!("{expected}\n"));
    println!(
        "large package: {lines} lines in 12 files compiled in {:.2} s, {} bytes of wasm",
        compile_time.as_secs_f64(),
        wasm.len()
    );
    let _ = std::fs::remove_dir_all(&package);
}

/// A10: appending to an array with one owner is amortised O(1): twice the
/// appends cost less than 2.5 times the instructions (a copy per append
/// would cost four times as much).
#[test]
fn stage0_append_is_amortized() {
    let program = |n: usize| {
        format!(
            "struct Node {{\n    var start: Int\n    var kind: Int\n}}\n\nfn main() {{\n    var xs: [Node] = []\n    var i = 0\n    while i < {n} {{\n        xs.leggTil(Node(start: i, kind: i % 7))\n        i += 1\n    }}\n    print(\"\\(xs.antall) \\(xs[{n} - 1].start)\")\n}}\n"
        )
    };
    let (small, small_log) = fuel_used("append", &program(20_000));
    let (large, large_log) = fuel_used("append", &program(40_000));
    assert_eq!(small_log, "20000 19999\n");
    assert_eq!(large_log, "40000 39999\n");
    let ratio = large as f64 / small as f64;
    println!("append: 20 000 cost {small}, 40 000 cost {large}, ratio {ratio:.2}");
    assert!(
        ratio < 2.5,
        "appending is not amortised O(1): ratio {ratio:.2}"
    );
}

/// A12: interpreter throughput on a fixed workload, recorded for the time
/// budget in the plan (section 13). This is a measurement, not a gate: the
/// assertion only checks that the workload ran and did real work.
#[test]
fn stage0_interpreter_throughput() {
    let src = read(&probe_dir().join("arena_drop_is_flat.varde"));
    let started = Instant::now();
    let (fuel, log) = fuel_used("arena_drop_is_flat", &src);
    let seconds = started.elapsed().as_secs_f64();
    assert_eq!(log, read(&probe_dir().join("arena_drop_is_flat.expected")));
    assert!(fuel > 1_000_000, "the workload did almost nothing: {fuel}");
    println!(
        "throughput: {fuel} instructions in {seconds:.2} s = {:.1} million/s ({} build)",
        fuel as f64 / seconds / 1e6,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
}

/// S12 (V10.3.1): the cost of typed ids (`struct ExprId { var node: Int }`)
/// against raw `Int` ids in the interpreter, on the arena shape the AST
/// uses: build a chain of 20 000 nodes, then walk it from the top. A
/// measurement for the plan, not a gate: the assertions only check that
/// both programs computed the same thing.
#[test]
fn stage0_typed_id_cost() {
    let program = |typed: bool| {
        let (decl, wrap, unwrap) = if typed {
            (
                "struct ExprId {\n    var node: Int\n}\n\n",
                "ExprId(node: i - 1)",
                "child.node",
            )
        } else {
            ("", "i - 1", "child")
        };
        let id = if typed { "ExprId" } else { "Int" };
        format!(
            "{decl}enum Kind {{\n    leaf(value: Int)\n    unary(operand: {id})\n}}\n\nstruct Node {{\n    var start: Int\n    var kind: Kind\n}}\n\n// The next id, or a negative number at the leaf.\nfn next(kind: Kind) -> Int {{\n    match kind {{\n        .leaf(value) => -1 - value\n        .unary(child) => {unwrap}\n    }}\n}}\n\nfn main() {{\n    var nodes: [Node] = [Node(start: 0, kind: Kind.leaf(value: 7))]\n    var i = 1\n    while i < 20000 {{\n        nodes.leggTil(Node(start: i, kind: Kind.unary(operand: {wrap})))\n        i += 1\n    }}\n    var at = nodes.antall - 1\n    var steps = 0\n    while at >= 0 {{\n        at = next(kind: nodes[at].kind)\n        steps += 1\n    }}\n    print(\"\\(steps) \\(at)\")\n}}\n"
        )
    };
    let (raw, raw_log) = fuel_used("ids_raw", &program(false));
    let (typed, typed_log) = fuel_used("ids_typed", &program(true));
    assert_eq!(raw_log, "20000 -8\n");
    assert_eq!(typed_log, raw_log);
    println!(
        "typed ids: {typed} instructions, raw Int: {raw}, ratio {:.2}",
        typed as f64 / raw as f64
    );
}
