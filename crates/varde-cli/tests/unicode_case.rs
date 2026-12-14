// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V11.5 (D159): `store()` and `små()` follow the one-to-one Unicode case
//! mapping for Latin-1, Latin Extended-A, Greek and Cyrillic, checked for
//! every code point against Rust's `char` case mapping.

fn run(src: &str) -> Vec<String> {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let out = varde_host_mock::run(&wasm).unwrap_or_else(|e| panic!("{e:?}"));
    out.log.lines().map(String::from).collect()
}

/// The code points the mapping covers, plus ASCII.
fn covered() -> Vec<char> {
    (0x20u32..0x7f)
        .chain(0xa0..0x180)
        .chain(0x370..0x500)
        .filter(|c| *c != 0x22 && *c != 0x5c)
        .filter_map(char::from_u32)
        .collect()
}

/// `c` mapped by `f` when that gives exactly one character, else `c`.
fn one_to_one<I: Iterator<Item = char>>(c: char, f: impl Fn(char) -> I) -> char {
    let mut it = f(c);
    match (it.next(), it.next()) {
        (Some(m), None) => m,
        _ => c,
    }
}

#[test]
fn every_covered_code_point_matches_rust() {
    let chars = covered();
    let mut src = String::from("fn main() {\n");
    for chunk in chars.chunks(40) {
        let text: String = chunk.iter().collect();
        src += &format!("print(\"{text}\".store())\nprint(\"{text}\".små())\n");
    }
    src += "}\n";
    let got = run(&src);
    assert_eq!(got.len(), chars.len().div_ceil(40) * 2);
    for (i, chunk) in chars.chunks(40).enumerate() {
        let up: String = chunk
            .iter()
            .map(|c| one_to_one(*c, |c| c.to_uppercase()))
            .collect();
        let low: String = chunk
            .iter()
            .map(|c| one_to_one(*c, |c| c.to_lowercase()))
            .collect();
        assert_eq!(got[2 * i], up, "store() of chunk {i}");
        assert_eq!(got[2 * i + 1], low, "små() of chunk {i}");
    }
}

#[test]
fn words_in_several_scripts() {
    let got = run(r#"fn main() {
print("ÆØÅ æøå ÿ Ÿ".små())
print("ÆØÅ æøå ÿ Ÿ".store())
print("Ελληνικά Ά ς σ".store())
print("ΕΛΛΗΝΙΚΆ Σ".små())
print("Привет, Мир! ёЁ".store())
print("Привет, Мир! ёЁ".små())
print("Łódź ŞİĞ ıi".store())
print("straße".store())
}
"#);
    assert_eq!(got[0], "æøå æøå ÿ ÿ");
    assert_eq!(got[1], "ÆØÅ ÆØÅ Ÿ Ÿ");
    assert_eq!(got[2], "ΕΛΛΗΝΙΚΆ Ά Σ Σ");
    assert_eq!(got[3], "ελληνικά σ");
    assert_eq!(got[4], "ПРИВЕТ, МИР! ЁЁ");
    assert_eq!(got[5], "привет, мир! ёё");
    // `İ` has no one-to-one capital; `ß` has none either.
    assert_eq!(got[6], "ŁÓDŹ ŞİĞ II");
    assert_eq!(got[7], "STRAßE");
}
