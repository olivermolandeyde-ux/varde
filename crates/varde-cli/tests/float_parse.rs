// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V11.1 (D155): `Float(String)` is correctly rounded, like the literal the
//! lexer reads and like Rust's `str::parse::<f64>`, and a text too large for
//! a double is not a number (`nil`) instead of infinity.

/// Compiles and runs `main`, returning what it printed.
fn run(src: &str) -> Vec<String> {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let out = varde_host_mock::run(&wasm).unwrap_or_else(|e| panic!("{e}"));
    out.log.lines().map(String::from).collect()
}

/// Hand-picked texts where a naive parser goes wrong: ties, the edges of the
/// subnormal and normal ranges, long digit strings, and plain short numbers.
const TRICKY: &[&str] = &[
    "0.5",
    "1e-10",
    "5.2199351819093e1",
    "1.7976931348623157e308",
    "1.7976931348623158e308",
    "2.2250738585072011e-308",
    "2.2250738585072014e-308",
    "4.9e-324",
    "5e-324",
    "2.4703282292062327e-324",
    "2.4703282292062328e-324",
    "2.4703282292062329e-324",
    "1e-323",
    "9007199254740992.0",
    "9007199254740993.0",
    "9007199254740994.0",
    "9007199254740995.0",
    "9007199254740993.0000000000000000000001",
    "9007199254740992.9999999999999999999999",
    "0.1",
    "0.2",
    "0.3",
    "3.14159265358979323846264338327950288",
    "123456789012345678901234567890.0",
    "0.000000000000000000000000000001",
    "1e22",
    "1e23",
    "8.5e-1",
    "7.0e-10",
    "1.00000000000000011102230246251565404236316680908203125",
    "1.00000000000000011102230246251565404236316680908203124",
    "1.00000000000000011102230246251565404236316680908203126",
    "4503599627370496.5",
    "4503599627370497.5",
    "0.0",
    "0.000",
    "100.0",
    "1e0",
    "6.02214076e23",
    "299792458.0",
];

/// Deterministic pseudo-random decimal texts of the form `d.ddde-12`.
fn random_texts(count: usize) -> Vec<String> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut texts = Vec::new();
    for _ in 0..count {
        let digits = 1 + (next() % 40) as usize;
        let mut s = String::new();
        s.push(char::from(b'1' + (next() % 9) as u8));
        s.push('.');
        for _ in 1..digits {
            s.push(char::from(b'0' + (next() % 10) as u8));
        }
        if digits == 1 {
            s.push('0');
        }
        let exp = (next() % 640) as i64 - 330;
        if next() % 8 != 0 {
            s.push_str(&format!("e{exp}"));
        }
        texts.push(s);
    }
    texts
}

#[test]
fn texts_parse_to_the_same_double_as_rust() {
    let mut texts: Vec<String> = TRICKY.iter().map(|s| s.to_string()).collect();
    texts.extend(random_texts(400));
    assert!(texts.len() >= 200);
    // The program compares each parse with the literal of the same text
    // (read by the lexer, exactly) and prints the ones that differ. A text
    // Rust reads as infinity must give nil instead.
    let mut body = String::new();
    let mut finite = 0;
    for t in &texts {
        let want: f64 = t.parse().expect("Rust reads it");
        if want.is_infinite() {
            body.push_str(&format!(
                "    if Float(\"{t}\") != nil {{ print(\"not nil: {t}\") }}\n"
            ));
        } else {
            finite += 1;
            body.push_str(&format!(
                "    if (Float(\"{t}\") ?? -1.0) != {t} {{ print(\"differs: {t}\") }}\n"
            ));
        }
    }
    assert!(finite >= 200);
    body.push_str("    print(\"done\")\n");
    let log = run(&format!("fn main() {{\n{body}}}\n"));
    assert_eq!(log, vec!["done".to_string()], "{log:?}");
}

#[test]
fn signs_zeros_and_limits() {
    let log = run(r#"fn main() {
    print("\(Float("-0.5") ?? 9.0)")
    print("\(1.0 / (Float("-1e-400") ?? 9.0) < 0.0)")
    print("\(1.0 / (Float("1e-400") ?? 9.0) > 0.0)")
    print("\(Float("1e309") == nil)")
    print("\(Float("-1e309") == nil)")
    print("\(Float("1e99999999999") == nil)")
    print("\(Float("1e-99999999999") ?? 9.0)")
    print("\(Float("0e99999999999") ?? 9.0)")
    print("\(Float("") == nil)")
    print("\(Float("1.") ?? 9.0)")
    print("\(Float(".5") ?? 9.0)")
    print("\(Float("1e") == nil)")
    print("\(Float("e1") == nil)")
    print("\(Float("1x") == nil)")
    print("\(Float("+1") == nil)")
    print("\(Float(" 1") == nil)")
    print("\(Float("1 ") == nil)")
    print("\(Float("inf") == nil)")
    print("\(Float("nan") == nil)")
    print("\(Float("0x10") == nil)")
    print("\(Float("1e+5") == nil)")
    print("\(Float("1E5") ?? 9.0)")
    print("\(Float("1e-2") ?? 9.0)")
}
"#);
    assert_eq!(
        log,
        [
            "-0.5", "true", "true", "true", "true", "true", "0.0", "0.0", "true", "1.0", "0.5",
            "true", "true", "true", "true", "true", "true", "true", "true", "true", "true",
            "100000.0", "0.01"
        ]
    );
}

#[test]
fn a_very_long_text_is_rounded_from_all_its_digits() {
    // 800 digits: the value is above a tie only because of the last digit, so
    // a parser that stops early rounds the wrong way. The expected double is
    // written back as a literal (`{:e}` is the shortest text that reads back).
    let above = format!("9007199254740993.{}1", "0".repeat(799));
    let below = format!("9007199254740992.{}9", "9".repeat(799));
    let mut body = String::new();
    for t in [&above, &below] {
        let want: f64 = t.parse().unwrap();
        let literal = format!("{want:e}");
        let literal = if literal.contains('.') {
            literal
        } else {
            literal.replacen('e', ".0e", 1)
        };
        body.push_str(&format!(
            "    print(\"\\((Float(\"{t}\") ?? -1.0) == {literal})\")\n"
        ));
    }
    let log = run(&format!("fn main() {{\n{body}}}\n"));
    assert_eq!(log, ["true", "true"]);
}
