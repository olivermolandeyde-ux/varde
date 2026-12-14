// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V11.2 (D156): `UInt64("...")` covers the whole range of the type, and a
//! `Float` of 2^63 or more converts to `UInt64` (up to just under 2^64).

fn run(src: &str) -> Result<Vec<String>, String> {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    varde_host_mock::run(&wasm).map(|out| out.log.lines().map(String::from).collect())
}

fn show(texts: &[&str]) -> Vec<String> {
    let mut body = String::new();
    for t in texts {
        body.push_str(&format!("    print(\"\\(tekst(x: UInt64(\"{t}\")))\")\n"));
    }
    let src = format!(
        "fn tekst(x: UInt64?) -> String {{\n    if let v = x {{\n        \"\\(v)\"\n    }} else {{\n        \"nil\"\n    }}\n}}\n\nfn main() {{\n{body}}}\n"
    );
    run(&src).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_text_of_every_u64_value_parses() {
    let got = show(&[
        "0",
        "9223372036854775807",
        "9223372036854775808",
        "18446744073709551615",
        "18446744073709551614",
        "+18446744073709551615",
        "000000000000000000000018446744073709551615",
        "10000000000000000000",
        "-0",
    ]);
    assert_eq!(
        got,
        [
            "0",
            "9223372036854775807",
            "9223372036854775808",
            "18446744073709551615",
            "18446744073709551614",
            "18446744073709551615",
            "18446744073709551615",
            "10000000000000000000",
            "0",
        ]
    );
}

#[test]
fn texts_that_are_not_a_u64_are_nil() {
    let got = show(&[
        "18446744073709551616",
        "18446744073709551620",
        "184467440737095516150",
        "99999999999999999999",
        "-1",
        "-18446744073709551615",
        "",
        "+",
        "-",
        "12a",
        " 1",
        "1.0",
    ]);
    assert_eq!(got, vec!["nil"; 12]);
}

#[test]
fn smaller_unsigned_types_still_check_their_own_range() {
    let log = run(r#"fn main() {
    print("\(UInt8("255") ?? 0) \(UInt8("256") == nil) \(UInt32("4294967295") ?? 0) \(UInt32("4294967296") == nil)")
    print("\(UInt16("65535") ?? 0) \(UInt16("65536") == nil) \(UInt8("-1") == nil)")
}
"#)
    .unwrap();
    assert_eq!(log, ["255 true 4294967295 true", "65535 true true"]);
}

#[test]
fn a_float_from_2_pow_63_to_2_pow_64_converts() {
    let log = run(r#"fn main() {
    print("\(UInt64(9223372036854775808.0))")
    print("\(UInt64(9223372036854777856.0))")
    print("\(UInt64(18446744073709549568.0))")
    print("\(UInt64(9223372036854775807.0))")
    print("\(UInt64(0.9))")
    print("\(UInt64(1e19))")
}
"#)
    .unwrap();
    assert_eq!(
        log,
        [
            "9223372036854775808",
            "9223372036854777856",
            "18446744073709549568",
            "9223372036854775808",
            "0",
            "10000000000000000000",
        ]
    );
}

#[test]
fn a_float_outside_the_u64_range_traps() {
    for x in ["18446744073709551616.0", "-1.0", "1e30", "0.0 / 0.0"] {
        let src = format!("fn main() {{\n    let x = {x}\n    print(\"\\(UInt64(x))\")\n}}\n");
        assert!(run(&src).is_err(), "UInt64({x}) did not trap");
    }
}
