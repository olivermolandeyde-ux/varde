// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Arithmetic that does not fit traps instead of wrapping (spec §4, D25).

fn run(body: &str) -> Result<String, String> {
    let src = format!("fn main() {{\n{body}\n}}\n");
    let wasm = varde_cli::compile(&src).map_err(|e| format!("compile: {e:?}"))?;
    varde_host_mock::run(&wasm).map(|o| o.log)
}

fn traps(body: &str) {
    match run(body) {
        Err(e) if !e.starts_with("compile:") => {}
        other => panic!("{body:?} should trap, got {other:?}"),
    }
}

#[test]
fn overflow_and_bad_division_trap() {
    for body in [
        "let a = 9223372036854775807\nprint(\"\\(a + 1)\")",
        "let a = -9223372036854775808\nprint(\"\\(a - 1)\")",
        "let a = 4611686018427387904\nprint(\"\\(a * 2)\")",
        "let a = -9223372036854775808\nprint(\"\\(-a)\")",
        "let a = 1\nlet b = 0\nprint(\"\\(a / b)\")",
        "let a = 1\nlet b = 0\nprint(\"\\(a % b)\")",
        "let a = -9223372036854775808\nprint(\"\\(a / -1)\")",
        "let a: Int8 = 127\nprint(\"\\(a + 1)\")",
        "let a: UInt8 = 0\nprint(\"\\(a - 1)\")",
        "let a: UInt64 = 18446744073709551615\nprint(\"\\(a + 1)\")",
        "let a: UInt64 = 4294967296\nprint(\"\\(a * a)\")",
        "let a = 300\nprint(\"\\(Int8(a))\")",
        "let a = -1\nprint(\"\\(UInt64(a))\")",
        "let f = 1.0e300\nprint(\"\\(Int(f))\")",
        "let s = 64\nprint(\"\\(1 << s)\")",
        "let s = -1\nprint(\"\\(1 >> s)\")",
        "let a = [1]\nprint(\"\\(a[1])\")",
        "let a = [1]\nlet i = -1\nprint(\"\\(a[i])\")",
        "var a = [1]\na[1] = 2",
        "let a: Int? = nil\nprint(\"\\(a!)\")",
    ] {
        traps(body);
    }
}

#[test]
fn values_at_the_edges_do_not_trap() {
    let ok = |body: &str, want: &str| assert_eq!(run(body).as_deref(), Ok(want), "{body}");
    ok(
        "let a: UInt64 = 18446744073709551615\nprint(\"\\(a)\")",
        "18446744073709551615\n",
    );
    ok(
        "let a: UInt64 = 4294967296\nprint(\"\\(a * 4294967295)\")",
        "18446744069414584320\n",
    );
    ok("let a: Int8 = -128\nprint(\"\\(a / 1)\")", "-128\n");
    ok(
        "let a: UInt8 = 255\nprint(\"\\(a >> 7) \\(a << 1)\")",
        "1 254\n",
    );
    ok(
        "for i in 9223372036854775806...9223372036854775807 {\nprint(\"\\(i)\")\n}",
        "9223372036854775806\n9223372036854775807\n",
    );
}
