// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The runtime that every compiled module carries, tested on its own: a
//! module built directly in IR calls the runtime functions and prints.

use varde_ir::builder::FuncBuilder;
use varde_ir::ir::{Module, ValType};
use varde_ir::rt::{Rt, static_str};

/// Runs `body` as `main` in a module with the runtime and returns the log.
fn run(body: impl FnOnce(&mut FuncBuilder, &Rt, &mut Module)) -> String {
    let mut m = Module::default();
    let rt = Rt::new(&mut m);
    let mut b = FuncBuilder::new(&[], &[]);
    body(&mut b, &rt, &mut m);
    m.add_func(b.finish("main", Some("main")));
    rt.finish(&mut m);
    let wasm = varde_wasmgen::emit(&m);
    varde_host_mock::run(&wasm)
        .unwrap_or_else(|e| panic!("{e}"))
        .log
}

/// Prints the string the code on the stack made, then releases it.
fn print_owned(b: &mut FuncBuilder, rt: &Rt) {
    let t = b.local(ValType::I32);
    b.tee(t);
    b.call(rt.print);
    b.get(t);
    b.call(rt.release);
}

fn print_live(b: &mut FuncBuilder, rt: &Rt) {
    b.global_get(rt.live);
    b.emit(varde_ir::ir::Instr::Op(varde_ir::ir::Op::I64ExtendI32U));
    b.call(rt.int_to_str);
    print_owned(b, rt);
}

/// D24 written again, independently of the IR version.
fn d24(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.into();
    }
    if x == 0.0 {
        // D157: `-0.0` keeps its sign.
        return if x.is_sign_negative() { "-0.0" } else { "0.0" }.into();
    }
    let mut a = x.abs();
    let mut e: i32 = 0;
    while a >= 10.0 {
        a /= 10.0;
        e += 1;
    }
    while a < 1.0 {
        a *= 10.0;
        e -= 1;
    }
    let mut d = (a * 1e14).round_ties_even() as i64;
    if d >= 1_000_000_000_000_000 {
        d /= 10;
        e += 1;
    }
    let digits = d.to_string();
    let s = digits.trim_end_matches('0');
    let s = if s.is_empty() { "0" } else { s };
    let sign = if x < 0.0 { "-" } else { "" };
    if (-5..16).contains(&e) {
        if e >= 0 {
            let e = e as usize;
            let int: String = (0..=e)
                .map(|i| s.as_bytes().get(i).map_or('0', |c| *c as char))
                .collect();
            let frac = if s.len() > e + 1 { &s[e + 1..] } else { "0" };
            format!("{sign}{int}.{frac}")
        } else {
            format!("{sign}0.{}{s}", "0".repeat((-e - 1) as usize))
        }
    } else {
        let frac = if s.len() > 1 { &s[1..] } else { "0" };
        format!("{sign}{}.{frac}e{e}", &s[..1])
    }
}

#[test]
// The values test the text form; they are not meant as constants.
#[allow(clippy::approx_constant, clippy::excessive_precision)]
fn floats_follow_d24() {
    let values = [
        5.0,
        3.14159,
        0.1 + 0.2,
        -2.5,
        1e20,
        1.5e-7,
        123456789012.5,
        0.0,
        -0.0,
        1.0 / 3.0,
        2.0f64.sqrt(),
        1e15,
        9.999999999999999e15,
        1e16,
        0.00001,
        0.000001,
        12.566370614359172,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        100.0,
        7.0,
        0.5,
    ];
    let log = run(|b, rt, _| {
        for v in values {
            b.f64(v);
            b.call(rt.float_to_str);
            print_owned(b, rt);
        }
        print_live(b, rt);
    });
    let expected: String = values.iter().map(|v| d24(*v) + "\n").collect::<String>() + "0\n";
    assert_eq!(log, expected);
    // A few by hand, so the reference itself is checked.
    for (v, text) in [
        (5.0, "5.0"),
        (0.1 + 0.2, "0.3"),
        (1e20, "1.0e20"),
        (1.5e-7, "1.5e-7"),
        (-2.5, "-2.5"),
        (3.14159, "3.14159"),
        (100.0, "100.0"),
    ] {
        assert_eq!(d24(v), text);
    }
}

#[test]
fn integers_bools_and_chars() {
    let ints = [0i64, 7, -7, 42, 1_000_000, i64::MAX, i64::MIN];
    let chars = ['a', 'æ', '€', '🙂'];
    let log = run(|b, rt, _| {
        for v in ints {
            b.i64(v);
            b.call(rt.int_to_str);
            print_owned(b, rt);
        }
        b.i64(-1);
        b.call(rt.uint_to_str);
        print_owned(b, rt);
        for v in [1, 0] {
            b.i32(v);
            b.call(rt.bool_to_str);
            print_owned(b, rt);
        }
        for c in chars {
            b.i32(c as i32);
            b.call(rt.char_to_str);
            print_owned(b, rt);
        }
        print_live(b, rt);
    });
    let mut expected: String = ints.iter().map(|v| format!("{v}\n")).collect();
    expected.push_str(&format!("{}\ntrue\nfalse\n", u64::MAX));
    expected.extend(chars.iter().map(|c| format!("{c}\n")));
    expected.push_str("0\n");
    assert_eq!(log, expected);
}

#[test]
fn strings_concat_compare_and_decode() {
    let log = run(|b, rt, m| {
        let blå = static_str(m, "blå");
        let bær = static_str(m, "bær🙂");
        // concat, then count code points and decode them one by one
        b.i32(blå as i32);
        b.i32(bær as i32);
        b.call(rt.str_concat);
        let s = b.local(ValType::I32);
        b.set(s);
        b.get(s);
        b.call(rt.print);
        b.get(s);
        b.call(rt.str_chars);
        b.call(rt.int_to_str);
        print_owned(b, rt);
        let i = b.local(ValType::I32);
        let r = b.local(ValType::I64);
        b.while_(
            |b| {
                b.get(i);
                b.get(s);
                b.load(varde_ir::ir::Mem::I32, varde_rt::layout::STR_LEN);
                b.op(varde_ir::ir::Op::I32LtU);
            },
            |b, _, _| {
                b.get(s);
                b.get(i);
                b.call(rt.str_next);
                b.tee(r);
                b.i64(32);
                b.op(varde_ir::ir::Op::I64ShrU);
                b.op(varde_ir::ir::Op::I32WrapI64);
                b.call(rt.char_to_str);
                print_owned(b, rt);
                b.get(r);
                b.op(varde_ir::ir::Op::I32WrapI64);
                b.set(i);
            },
        );
        for (x, y) in [(blå, bær), (bær, blå), (blå, blå)] {
            b.i32(x as i32);
            b.i32(y as i32);
            b.call(rt.str_cmp);
            b.op(varde_ir::ir::Op::I64ExtendI32S);
            b.call(rt.int_to_str);
            print_owned(b, rt);
        }
        b.get(s);
        b.call(rt.release);
        print_live(b, rt);
    });
    assert_eq!(log, "blåbær🙂\n7\nb\nl\nå\nb\næ\nr\n🙂\n-1\n1\n0\n0\n");
}

#[test]
fn overflow_traps() {
    for (f, a, b_val) in [
        ("add", i64::MAX, 1),
        ("sub", i64::MIN, 1),
        ("mul", i64::MAX, 2),
        ("mul", -1, i64::MIN),
    ] {
        let mut m = Module::default();
        let rt = Rt::new(&mut m);
        let mut b = FuncBuilder::new(&[], &[]);
        b.i64(a);
        b.i64(b_val);
        b.call(match f {
            "add" => rt.add_ovf,
            "sub" => rt.sub_ovf,
            _ => rt.mul_ovf,
        });
        b.drop_value();
        m.add_func(b.finish("main", Some("main")));
        rt.finish(&mut m);
        let err = varde_host_mock::run(&varde_wasmgen::emit(&m)).unwrap_err();
        assert!(err.starts_with("trap"), "{f}: {err}");
    }
}

#[test]
fn freed_blocks_are_reused() {
    let log = run(|b, rt, _| {
        // Allocate and free 10 000 strings: memory must not grow each time.
        let i = b.local(ValType::I32);
        b.while_(
            |b| {
                b.get(i);
                b.i32(10_000);
                b.op(varde_ir::ir::Op::I32LtU);
            },
            |b, _, _| {
                b.i64(123_456);
                b.call(rt.int_to_str);
                b.call(rt.release);
                b.get(i);
                b.i32(1);
                b.op(varde_ir::ir::Op::I32Add);
                b.set(i);
            },
        );
        b.emit(varde_ir::ir::Instr::MemorySize);
        b.op(varde_ir::ir::Op::I64ExtendI32U);
        b.call(rt.int_to_str);
        print_owned(b, rt);
        print_live(b, rt);
    });
    assert_eq!(log, "2\n0\n");
}
