// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V11.3 (D157): a `Float32` is written with the fewest digits that read back
//! as the same `Float32` (`0.1` is `0.1`, not `0.100000001490116`), and
//! `-0.0` is written `-0.0`. A `Float` keeps D24's 15 significant digits.

// The literals are test values chosen for their digits, not approximations.
#![allow(clippy::excessive_precision, clippy::approx_constant)]

fn run(src: &str) -> Vec<String> {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let out = varde_host_mock::run(&wasm).unwrap_or_else(|e| panic!("{e}"));
    out.log.lines().map(String::from).collect()
}

/// The text of `x` by D24's layout, from Rust's shortest digits for `x`.
fn expected(x: f32) -> String {
    if x == 0.0 {
        return "0.0".into();
    }
    let sci = format!("{:e}", x.abs());
    let (mant, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let sign = if x < 0.0 { "-" } else { "" };
    if (-5..16).contains(&exp) {
        let n = digits.len() as i32;
        let body = if exp >= 0 {
            if n <= exp + 1 {
                format!("{}{}.0", digits, "0".repeat((exp + 1 - n) as usize))
            } else {
                format!(
                    "{}.{}",
                    &digits[..(exp + 1) as usize],
                    &digits[(exp + 1) as usize..]
                )
            }
        } else {
            format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        };
        format!("{sign}{body}")
    } else {
        let rest = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{sign}{}.{rest}e{exp}", &digits[..1])
    }
}

fn values() -> Vec<f32> {
    let mut v = vec![
        0.1,
        0.2,
        0.3,
        0.5,
        1.0,
        1.5,
        3.14159265,
        1.0 / 3.0,
        2.0 / 3.0,
        16777216.0,
        16777217.0,
        100.0,
        1e7,
        1e10,
        123456.789,
        0.00001,
        0.000001,
        0.0001,
        3.4028235e38,
        1.17549435e-38,
        1.4e-45,
        1e-44,
        7.0e-45,
        9.999999e-6,
        9.9999995e15,
        1e16,
        1.5e20,
        33554432.0,
        0.33333334,
        8388608.5,
    ];
    // Every power of two (the interval below is half as wide) and of ten.
    for k in -149..=127 {
        v.push(2f32.powi(k));
    }
    for k in -45..=38 {
        v.push(format!("1e{k}").parse().unwrap());
    }
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    while v.len() < 3000 {
        let x = f32::from_bits(next() as u32);
        if x.is_finite() {
            v.push(x);
        }
    }
    v.extend(v.clone().iter().take(40).map(|x| -x));
    v
}

#[test]
fn float32_is_written_with_the_fewest_digits_that_read_back() {
    let mut body = String::new();
    let mut want = Vec::new();
    for x in values() {
        let mut text = format!("{x:e}");
        if !text.contains('.') && !text.contains('e') {
            text.push_str(".0");
        }
        // The literal is read as a `Float` and narrowed: it must give `x`.
        let wide: f64 = text.parse().unwrap();
        if wide as f32 != x {
            continue;
        }
        let sign = if x < 0.0 { "-" } else { "" };
        let lit = text.trim_start_matches('-');
        let lit = if lit.contains('.') || !lit.contains('e') {
            lit.to_string()
        } else {
            lit.replacen('e', ".0e", 1)
        };
        body.push_str(&format!(
            "    let a{i}: Float32 = {sign}{lit}\n    print(\"\\(a{i})\")\n",
            i = want.len()
        ));
        want.push(expected(x));
    }
    assert!(want.len() >= 300);
    let log = run(&format!("fn main() {{\n{body}}}\n"));
    assert_eq!(log.len(), want.len());
    for (i, (g, w)) in log.iter().zip(&want).enumerate() {
        assert_eq!(g, w, "value {i}");
    }
}

#[test]
fn float32_inside_collections_is_short_too() {
    let log = run(r#"fn main() {
    let a: Float32 = 0.1
    let xs: [Float32] = [0.1, 0.25, 1.5]
    print("\(a) \(xs)")
}
"#);
    assert_eq!(log, ["0.1 [0.1, 0.25, 1.5]"]);
}

#[test]
fn negative_zero_is_written_with_its_sign() {
    let log = run(r#"fn main() {
    let z = 0.0
    let f: Float32 = 0.0
    print("\(-z) \(z) \(-f) \(f) \(-1.5) \(0.0 * -1.0)")
}
"#);
    assert_eq!(log, ["-0.0 0.0 -0.0 0.0 -1.5 -0.0"]);
}

#[test]
fn float_keeps_fifteen_digits() {
    let log = run(r#"fn main() {
    print("\(0.1 + 0.2) \(1.0 / 3.0) \(9007199254740994.0) \(0.1)")
}
"#);
    assert_eq!(log, ["0.3 0.333333333333333 9007199254740990.0 0.1"]);
}
