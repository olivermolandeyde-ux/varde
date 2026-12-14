// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Reference counts that cancel (`src/rc.rs`): a `retain` and the `release` of
//! the same object with no call between them disappear, and nothing else does.
//! The programs are real Varde, compiled by the Varde compiler; they run
//! natively on x86-64 and have to print what the interpreter-checked answer is.

#[path = "support/native_module.rs"]
mod native_module;
#[path = "support/x86_native.rs"]
mod x86_native;

use varde_aot::Op;

fn calls(program: &varde_aot::Program) -> usize {
    program
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i.op, Op::Call(_)))
        .count()
}

fn compile(source: &str) -> Vec<u8> {
    varde_cli::compile(source).unwrap_or_else(|e| panic!("{e:?}"))
}

fn run_native(wasm: &[u8]) -> String {
    if cfg!(not(target_arch = "x86_64")) {
        return String::new();
    }
    native_module::Program::new(wasm).run()
}

const FIELD_READS: &str = r#"
class Boks { var v: Int }
fn bruk(b: Boks) -> Int { b.v }
fn main() {
    var liste: [Boks] = []
    var i = 0
    while i < 1000 {
        liste.leggTil(Boks(v: i % 7))
        i += 1
    }
    var s = 0
    var r = 0
    while r < 50 {
        var j = 0
        while j < 1000 {
            s += liste[j].v + bruk(b: liste[j])
            j += 1
        }
        r += 1
    }
    print("\(s)")
}
"#;

fn expected_field_reads() -> String {
    let mut s = 0i64;
    for _ in 0..50 {
        for j in 0..1000i64 {
            s += 2 * (j % 7);
        }
    }
    format!("{s}\n")
}

#[test]
fn field_reads_lose_their_retains_and_releases_and_still_agree() {
    let wasm = compile(FIELD_READS);
    let module = varde_wasm::decode(&wasm).expect("decodes");
    let raw = varde_aot::lower_unoptimized(&module).expect("lowers");
    let optimised = varde_aot::lower_x86_64(&module).expect("lowers");
    // Every `liste[j].v` retained and released both the array and the element:
    // the pairs go, the real work stays.
    let (before, after) = (calls(&raw), calls(&optimised));
    assert!(after < before, "{after} calls after, {before} before");
    assert_eq!(
        run_native(&wasm),
        if cfg!(target_arch = "x86_64") {
            expected_field_reads()
        } else {
            String::new()
        }
    );
}

/// Objects that are really dropped must still be freed: a count that never
/// reached zero would leak, one that went too low would free a live object and
/// the sums would be wrong or the run would trap.
#[test]
fn dropping_objects_still_frees_them() {
    let source = r#"
class Boks { var v: Int }
fn lag(n: Int) -> Boks { Boks(v: n) }
fn main() {
    var s = 0
    var i = 0
    while i < 300000 {
        let b = lag(n: i % 10)
        let c = b
        s += b.v + c.v
        i += 1
    }
    print("\(s)")
}
"#;
    let wasm = compile(source);
    let want: i64 = (0..300_000i64).map(|i| 2 * (i % 10)).sum();
    if cfg!(target_arch = "x86_64") {
        assert_eq!(run_native(&wasm), format!("{want}\n"));
    }
}

/// The hold a `retain` keeps on an object matters when a call between it and
/// the `release` drops the other reference: the pair must stay, or the object
/// is freed under the reader and its memory reused.
#[test]
fn a_hold_across_a_call_is_kept() {
    let source = r#"
class Boks { var v: Int }
class Holder { var b: Boks }
fn bytt(h: Holder) { h.b = Boks(v: 99) }
fn main() {
    let h = Holder(b: Boks(v: 7))
    let x = h.b
    bytt(h: h)
    let y = Boks(v: 55)
    print("\(x.v) \(y.v) \(h.b.v)")
}
"#;
    let wasm = compile(source);
    if cfg!(target_arch = "x86_64") {
        assert_eq!(run_native(&wasm), "7 55 99\n");
    }
}
