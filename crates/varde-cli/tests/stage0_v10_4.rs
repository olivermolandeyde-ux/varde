// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Stage0 probes for V10.4.0 (`docs/milestones/v10.4.md`, step 4.0).
//!
//! The type checker in Varde changes elements of tables in place (solved
//! type variables, declarations filled in during resolution, interning
//! tables), which the V10.3 parser never did. These probes measure what
//! stage0 does with that, before the checker is built on it.
//!
//! The cost probes compare the engine's fuel (instructions) for two sizes:
//! an operation that is done in place costs the same per call at both
//! sizes; one that copies the table grows with it.

use std::path::{Path, PathBuf};

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// Enough for the largest probe (a few million table operations).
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

/// Every program in `tests/stage0_v10_4/`. `every_probe_file_is_run` keeps
/// this list and the directory in step.
const PROBES: &[&str] = &[
    "element_write_after_clear_traps",
    "element_write_order",
    "field_store_semantics",
    "type_table",
];

fn probe_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/stage0_v10_4")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Runs `tests/stage0_v10_4/<stem>.varde` and compares its log with
/// `<stem>.expected`; every object must be freed (`live == 0`). A program
/// with a line `// expect-trap: <text>` must trap with a message containing
/// `<text>`, after logging exactly the expected text.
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
    let (log, result) = varde_host_mock::run_logged(&wasm, PROBE_FUEL);
    match (trap, result) {
        (None, Ok(output)) => {
            assert_eq!(output.log, expected, "{stem}: log differs");
            assert_eq!(output.live, Some(0), "{stem}: objects alive after main");
        }
        (None, Err(e)) => panic!("{stem} failed: {e}\nlog so far:\n{log}"),
        (Some(t), Ok(output)) => panic!(
            "{stem} should trap with {t:?}, but finished:\n{}",
            output.log
        ),
        (Some(t), Err(e)) => {
            assert!(
                e.contains(&t),
                "{stem}: expected a trap with {t:?}, got {e:?}"
            );
            assert_eq!(log, expected, "{stem}: log before the trap differs");
        }
    }
}

#[test]
fn every_probe_file_is_run() {
    let mut on_disk = Vec::new();
    for entry in std::fs::read_dir(probe_dir()).expect("tests/stage0_v10_4 exists") {
        let path = entry.expect("entry").path();
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        match path.extension().and_then(|e| e.to_str()) {
            Some("varde") => on_disk.push(stem),
            Some("expected") => assert!(
                path.with_extension("varde").exists(),
                "{} has no program",
                path.display()
            ),
            _ => panic!("unexpected file in tests/stage0_v10_4: {}", path.display()),
        }
    }
    on_disk.sort();
    let mut listed: Vec<String> = PROBES.iter().map(|s| s.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "tests/stage0_v10_4 and PROBES differ");
}

/// D114: writes into arrays and structs held by class fields keep value
/// semantics (copies, aliases, compound assignment, dictionaries, a value
/// that changes the same field) and free everything. The expected log is
/// the one stage0 gave before D114, except one line: before D115 the write
/// `t.xs[2] = t.vokse()` was lost (`... 3 49`); now it lands (`... 53 49`).
#[test]
fn stage0_field_store_semantics() {
    probe("field_store_semantics");
}

/// D115: Varde code that runs during a write to an array element (the
/// value, an index, the arguments of a mutating method) may grow the same
/// array; the write lands in the array as it is afterwards.
#[test]
fn stage0_element_write_order() {
    probe("element_write_order");
}

/// D115: a write whose value empties the array traps on the index check
/// instead of writing past the end.
#[test]
fn stage0_element_write_after_clear_traps() {
    probe("element_write_after_clear_traps");
}

/// The type table the checker needs: an enum with array and struct
/// payloads, key strings, a sorted table with binary search and in-place
/// changes in a class (D110, D114).
#[test]
fn stage0_type_table() {
    probe("type_table");
}

/// Known gap: `==` on a struct or enum that holds an array type-checks
/// but cannot be lowered (E0294), and arrays themselves are not
/// `Equatable`. The type checker compares types through their key strings
/// instead (D110). This probe changes only together with a D decision.
#[test]
fn stage0_known_gap_equality_with_arrays() {
    let src = "struct S: Equatable {\n    var xs: [Int]\n}\n\nfn main() {\n    print(\"\\(S(xs: [1]) == S(xs: [1]))\")\n}\n";
    let errors = varde_cli::compile(src).expect_err("equality with arrays now compiles");
    let messages: Vec<String> = errors.iter().map(|d| d.message.clone()).collect();
    assert_eq!(
        messages,
        ["this is valid Varde, but the compiler cannot generate code for it yet"],
        "{messages:?}"
    );
}

const RECURSION: &str = "enum Fel: Error {
    dyp
}

class C {
    var n: Int = 0

    fn a(d: Int) throws -> Int {
        if d == 0 {
            return 0
        }
        return try self.b(d: d) + 1
    }

    fn b(d: Int) throws -> Int {
        if d < 0 {
            throw Fel.dyp
        }
        return try self.c(d: d)
    }

    fn c(d: Int) throws -> Int {
        self.n += 1
        return try self.a(d: d - 1)
    }
}

fn main() {
    let c = C()
    do {
        print(\"\\(try c.a(d: DEPTH))\")
    } catch {
        print(\"fel\")
    }
}
";

/// Whether the three-method cycle of `RECURSION` reaches `depth` levels
/// without a trap.
fn recursion_ok(depth: usize) -> bool {
    let src = RECURSION.replace("DEPTH", &depth.to_string());
    let wasm = compile("recursion", &src);
    let (_, result) = varde_host_mock::run_logged(&wasm, PROBE_FUEL);
    match result {
        Ok(output) => {
            assert_eq!(output.log, format!("{depth}\n"));
            true
        }
        Err(e) => {
            assert!(e.contains("call stack exhausted"), "recursion: {e}");
            false
        }
    }
}

/// D113: the frames a recursive descent in the checker uses. A cycle of
/// three methods on a class, with `throws`, `try` and a field update in
/// each level, the shape of `expr` -> `binary` -> `expr` in the checker.
/// Each Varde call takes one engine frame, so one level costs three, and
/// the 10 000 frames allow about 3 300 levels.
#[test]
fn stage0_recursion_frames_per_call() {
    let (mut low, mut high) = (1, 10_000);
    assert!(recursion_ok(low));
    assert!(!recursion_ok(high));
    while low + 1 < high {
        let middle = (low + high) / 2;
        if recursion_ok(middle) {
            low = middle
        } else {
            high = middle
        }
    }
    let frames = 10_000.0 / low as f64;
    println!("recursion: {low} levels of three calls, {frames:.2} frames per level");
    assert!(
        (2.9..3.1).contains(&frames),
        "a Varde call no longer takes one frame ({frames:.2} per level of three calls)"
    );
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

/// Fuel per operation: the program with `ops` operations minus the same
/// program with none, divided by `ops`.
fn per_op(name: &str, program: impl Fn(usize, usize) -> String, size: usize, ops: usize) -> f64 {
    let (with, log) = fuel_used(name, &program(size, ops));
    let (without, _) = fuel_used(name, &program(size, 0));
    assert!(!log.is_empty(), "{name}: no output");
    (with - without) as f64 / ops as f64
}

/// Prints the cost at two sizes and returns the ratio large/small.
fn ratio(name: &str, program: impl Fn(usize, usize) -> String + Copy) -> f64 {
    ratio_at(name, program, 2_000, 20_000, 2_000)
}

/// `ratio` with chosen sizes and number of operations.
fn ratio_at(
    name: &str,
    program: impl Fn(usize, usize) -> String + Copy,
    small_size: usize,
    large_size: usize,
    ops: usize,
) -> f64 {
    let small = per_op(name, program, small_size, ops);
    let large = per_op(name, program, large_size, ops);
    let r = large / small;
    println!(
        "{name}: {small:.0} instructions per operation at {small_size} elements, {large:.0} at {large_size} (ratio {r:.2})"
    );
    r
}

const ELEMENT_STORE: &str = "class T {
    var xs: [Int] = []

    fn fyll(n: Int) {
        var i = 0
        while i < n {
            self.xs.leggTil(0)
            i += 1
        }
    }

    fn sett(ops: Int) {
        var i = 0
        while i < ops {
            self.xs[i % self.xs.antall] = i
            i += 1
        }
    }
}

fn main() {
    let t = T()
    t.fyll(n: SIZE)
    t.sett(ops: OPS)
    print(\"\\(t.xs.antall)\")
}
";

/// `self.xs[i] = v` on an array field of a class.
#[test]
fn stage0_class_field_element_store_cost() {
    let r = ratio("element_store", |size, ops| {
        ELEMENT_STORE
            .replace("SIZE", &size.to_string())
            .replace("OPS", &ops.to_string())
    });
    assert!(
        r < 1.5,
        "the cost grows with the array (ratio {r:.2}): the write copies it"
    );
}

const NESTED_STORE: &str = "struct Decl {
    var navn: String
    var antall: Int
    var felt: [Int]
}

class T {
    var decls: [Decl] = []

    fn fyll(n: Int) {
        var i = 0
        while i < n {
            self.decls.leggTil(Decl(navn: \"d\\(i)\", antall: 0, felt: []))
            i += 1
        }
    }

    fn sett(ops: Int) {
        var i = 0
        while i < ops {
            self.decls[i % self.decls.antall].antall += 1
            i += 1
        }
    }
}

fn main() {
    let t = T()
    t.fyll(n: SIZE)
    t.sett(ops: OPS)
    print(\"\\(t.decls.antall)\")
}
";

/// `self.decls[i].antall += 1`: a field of a struct in an array field.
#[test]
fn stage0_class_field_nested_store_cost() {
    let r = ratio("nested_store", |size, ops| {
        NESTED_STORE
            .replace("SIZE", &size.to_string())
            .replace("OPS", &ops.to_string())
    });
    assert!(
        r < 1.5,
        "the cost grows with the array (ratio {r:.2}): the write copies it"
    );
}

/// `self.decls[i].felt.leggTil(x)`: an array inside a struct in an array
/// field.
#[test]
fn stage0_class_field_nested_append_cost() {
    let r = ratio("nested_append", |size, ops| {
        NESTED_STORE
            .replace("SIZE", &size.to_string())
            .replace("OPS", &ops.to_string())
            .replace(
                "self.decls[i % self.decls.antall].antall += 1",
                "self.decls[i % self.decls.antall].felt.leggTil(i)",
            )
    });
    assert!(
        r < 1.5,
        "the cost grows with the array (ratio {r:.2}): the write copies it"
    );
}

const LOCAL_STORE: &str = "fn main() {
    var xs: [Int] = []
    var i = 0
    while i < SIZE {
        xs.leggTil(0)
        i += 1
    }
    var j = 0
    while j < OPS {
        xs[j % xs.antall] = j
        j += 1
    }
    print(\"\\(xs.antall)\")
}
";

/// `xs[i] = v` on a local array.
#[test]
fn stage0_local_element_store_cost() {
    let r = ratio("local_store", |size, ops| {
        LOCAL_STORE
            .replace("SIZE", &size.to_string())
            .replace("OPS", &ops.to_string())
    });
    assert!(
        r < 1.5,
        "the cost grows with the array (ratio {r:.2}): the write copies it"
    );
}

const SORTED_INSERT: &str = "class Tabell {
    var keys: [Int] = []

    fn finn(key: Int) -> Int {
        var lo = 0
        var hi = self.keys.antall
        while lo < hi {
            let mid = (lo + hi) / 2
            if self.keys[mid] < key {
                lo = mid + 1
            } else {
                hi = mid
            }
        }
        lo
    }

    fn sett(key: Int) {
        let at = self.finn(key: key)
        self.keys.leggTil(key)
        var i = self.keys.antall - 1
        while i > at {
            self.keys[i] = self.keys[i - 1]
            i -= 1
        }
        self.keys[at] = key
    }
}

fn main() {
    let t = Tabell()
    var i = 0
    while i < SIZE {
        t.keys.leggTil(i * 2)
        i += 1
    }
    var j = 0
    while j < OPS {
        t.sett(key: KEY)
        j += 1
    }
    print(\"\\(t.keys.antall)\")
}
";

/// D110: inserting into a sorted table costs a binary search plus moving
/// the entries after the new one. Keys that arrive almost in order (the
/// spans of expression types, recorded as each expression is finished)
/// move few entries, so the cost does not grow with the table.
#[test]
fn stage0_sorted_insert_in_order_is_cheap() {
    let r = ratio("sorted_insert_in_order", |size, ops| {
        SORTED_INSERT
            .replace("SIZE", &size.to_string())
            .replace("OPS", &ops.to_string())
            .replace("KEY", "SIZE * 2 + j")
            .replace("SIZE", &size.to_string())
    });
    assert!(
        r < 1.5,
        "inserting near the end grows with the table (ratio {r:.2})"
    );
}

/// D110: keys in random order move half the table on average, so the cost
/// grows with the table. Measured here so the checker uses sorted tables
/// only where the keys arrive almost in order or the table stays small
/// (interned types: hundreds to a few thousand).
#[test]
fn stage0_sorted_insert_at_random_grows_with_the_table() {
    let r = ratio_at(
        "sorted_insert_random",
        |size, ops| {
            SORTED_INSERT
                .replace("SIZE", &size.to_string())
                .replace("OPS", &ops.to_string())
                .replace("KEY", "(j * 7919 % SIZE) * 2 + 1")
                .replace("SIZE", &size.to_string())
        },
        500,
        5_000,
        200,
    );
    assert!(
        r > 3.0,
        "inserting at random no longer grows with the table (ratio {r:.2}); update D110"
    );
}

const MUT_FN_ON_FIELD: &str = "struct Liste {
    var xs: [Int]

    mut fn legg(x: Int) {
        self.xs.leggTil(x)
    }
}

class T {
    var liste: Liste = Liste(xs: [])
}

fn main() {
    let t = T()
    var i = 0
    while i < SIZE {
        t.liste.xs.leggTil(i)
        i += 1
    }
    var j = 0
    while j < OPS {
        t.liste.legg(x: j)
        j += 1
    }
    print(\"\\(t.liste.xs.antall)\")
}
";

/// Known gap (`docs/STUBS.md`): a Varde `mut fn` on a struct held by a
/// class field copies the struct's array, because the method runs Varde
/// code that could read the field (no exclusive access, D114). The type
/// checker keeps its large mutable state in classes, whose methods change
/// their fields in place. This probe changes only with a D decision.
#[test]
fn stage0_known_gap_mut_fn_on_class_field_copies() {
    let r = ratio_at(
        "mut_fn_on_field",
        |size, ops| {
            MUT_FN_ON_FIELD
                .replace("SIZE", &size.to_string())
                .replace("OPS", &ops.to_string())
        },
        500,
        5_000,
        200,
    );
    assert!(
        r > 3.0,
        "a mut fn on a class field no longer copies (ratio {r:.2}); update docs/STUBS.md and D114"
    );
}
