// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Shared by the backend tests (V10.5.7, V10.5.8): a Varde driver program
//! that calls `compile_source` on many sources and prints the module or the
//! diagnostics of each, and the same text made by Rust.

use super::corpus;
use super::lex_dump::source_literal;
use super::varde_driver;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
pub const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts per test.
pub const PARTS: usize = 4;

/// The bytes, 32 to a line with the offset in front, as the driver prints
/// them.
pub fn wasm_lines(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, chunk) in bytes.chunks(32).enumerate() {
        out.push_str(&format!("W {:06x} ", i * 32));
        for b in chunk {
            out.push_str(&format!("{b:02x}"));
        }
        out.push('\n');
    }
    out
}

/// The diagnostics as the compiler writes them (D165): the full report of
/// each one, as `Diagnostic::report` makes it, in English, with the file
/// name the ABI uses. The reports are joined with a line break.
pub fn diagnostic_lines(src: &str, errors: &[varde_syntax::Diagnostic]) -> String {
    diagnostic_reports(src, errors, varde_syntax::Lang::English)
}

/// `diagnostic_lines` in a language.
pub fn diagnostic_reports(
    src: &str,
    errors: &[varde_syntax::Diagnostic],
    lang: varde_syntax::Lang,
) -> String {
    errors
        .iter()
        .map(|d| d.report("<input>", src, lang))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What Rust makes of a source: the bytes of `compile`, or the text of its
/// diagnostics.
pub fn rust_text(src: &str) -> String {
    rust_text_unit(src, None)
}

/// `rust_text` for one named unit of the file.
pub fn rust_text_unit(src: &str, unit: Option<&str>) -> String {
    rust_text_in(src, unit, varde_syntax::Lang::English)
}

/// `rust_text_unit` with the diagnostics in a language.
pub fn rust_text_in(src: &str, unit: Option<&str>, lang: varde_syntax::Lang) -> String {
    let src = src.to_string();
    let unit = unit.map(str::to_string);
    corpus::big_stack(
        move || match varde_cli::compile_unit(&src, unit.as_deref()) {
            Ok(wasm) => wasm_lines(&wasm),
            Err(errors) => format!("ERROR {}\n", diagnostic_reports(&src, &errors, lang)),
        },
    )
}

/// A case name may end in `#Unit`: the unit of the file to build.
pub fn split_unit(name: &str) -> (&str, Option<&str>) {
    match name.split_once('#') {
        Some((n, u)) => (n, Some(u)),
        None => (name, None),
    }
}

pub const PRINT_WASM: &str = "fn print_wasm(bytes: [UInt8]) {\n    var at = 0\n    while at < bytes.antall {\n        var chunk: [UInt8] = []\n        var i = at\n        while i < at + 32 && i < bytes.antall {\n            chunk.leggTil(bytes[i])\n            i += 1\n        }\n        let off = [UInt8(at / 65536), UInt8((at / 256) % 256), UInt8(at % 256)]\n        print(\"W \\(hex_text(off)) \\(hex_text(chunk))\")\n        at += 32\n    }\n}\n\n";

/// The driver: one function per source.
pub fn driver(cases: &[(String, String)]) -> (String, String) {
    driver_in(cases, varde_syntax::Lang::English)
}

/// `driver`, asking for the diagnostics in a language: the Norwegian ones go
/// through `compile_unit_source_lang`.
pub fn driver_in(cases: &[(String, String)], lang: varde_syntax::Lang) -> (String, String) {
    let norwegian = lang == varde_syntax::Lang::Norwegian;
    let mut main = format!("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n{PRINT_WASM}");
    let mut calls = String::new();
    let mut expected = String::new();
    for (i, (name, src)) in cases.iter().enumerate() {
        let (_, unit) = split_unit(name);
        let unit_arg = unit.map_or("nil".to_string(), |u| format!("\"{u}\""));
        let call = if norwegian {
            format!(
                "compile_unit_source_lang({}, {unit_arg}, \"no\")",
                source_literal(src)
            )
        } else {
            format!("compile_unit_source({}, {unit_arg})", source_literal(src))
        };
        main.push_str(&format!(
            "fn case{i}() {{\n    print(\"FILE {name}\")\n    match {call} {{\n        .ok(bytes) => print_wasm(bytes)\n        .feil(text) => print(\"ERROR \\(text)\")\n    }}\n}}\n\n"
        ));
        calls.push_str(&format!("    case{i}()\n"));
        expected.push_str(&format!("FILE {name}\n{}", rust_text_in(src, unit, lang)));
    }
    main.push_str("fn main() {\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

/// The cases of a text: the name after `FILE ` and the lines below it.
pub fn split_cases(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("FILE ") {
            out.push((name.to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out
}

/// The module a case printed, from its `W` lines.
pub fn module_bytes(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("W ") else {
            return Vec::new();
        };
        let hex = rest.split(' ').nth(1).unwrap_or("");
        for i in (0..hex.len()).step_by(2) {
            bytes.push(u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"));
        }
    }
    bytes
}

/// Runs the sources in `PARTS` parallel programs and returns what each
/// printed, by name; fails on a difference from Rust.
pub fn run_in_parts(tag: &str, cases: Vec<(String, String)>) -> Vec<(String, String)> {
    run_parts(tag, cases, false).0
}

/// Whether Varde answers "not ported yet" (a V10.6 part: `app`, `tjeneste`,
/// `kompilator`, async) where Rust makes a module.
pub fn is_pending(got: &str, want: &str) -> bool {
    got.starts_with("ERROR") && got.contains("not ported yet") && !want.starts_with("ERROR")
}

/// Like `run_in_parts`. With `allow_pending`, a source that only fails
/// because the Varde compiler has not ported a V10.6 part is not a failure:
/// its name is returned in the second list, for the test to compare with
/// the list it expects.
pub fn run_parts(
    tag: &str,
    cases: Vec<(String, String)>,
    allow_pending: bool,
) -> (Vec<(String, String)>, Vec<String>) {
    run_parts_with(tag, cases, allow_pending, false)
}

/// `run_parts`. With `any_pending`, a "not ported yet" answer is pending
/// also when Rust gives an error (a unit with a mistake in it: the error
/// comes from the part that is not ported).
pub fn run_parts_with(
    tag: &str,
    cases: Vec<(String, String)>,
    allow_pending: bool,
    any_pending: bool,
) -> (Vec<(String, String)>, Vec<String>) {
    run_parts_lang(
        tag,
        cases,
        allow_pending,
        any_pending,
        varde_syntax::Lang::English,
    )
}

/// `run_in_parts` with the diagnostics in a language.
pub fn run_in_parts_lang(
    tag: &str,
    cases: Vec<(String, String)>,
    lang: varde_syntax::Lang,
) -> Vec<(String, String)> {
    run_parts_lang(tag, cases, false, false, lang).0
}

/// `run_parts_with` with the diagnostics in a language.
pub fn run_parts_lang(
    tag: &str,
    cases: Vec<(String, String)>,
    allow_pending: bool,
    any_pending: bool,
    lang: varde_syntax::Lang,
) -> (Vec<(String, String)>, Vec<String>) {
    let chunk = cases.len().div_ceil(PARTS).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, expected) = driver_in(&part, lang);
                let actual = varde_driver::run(&tag, &main, FUEL);
                let a = split_cases(&actual);
                let e = split_cases(&expected);
                assert_eq!(
                    a.len(),
                    e.len(),
                    "{tag}: the driver printed {} cases, Rust {}",
                    a.len(),
                    e.len()
                );
                let mut failure = None;
                let mut pending = Vec::new();
                for ((name, got), (_, want)) in a.iter().zip(&e) {
                    if got != want
                        && allow_pending
                        && (is_pending(got, want)
                            || (any_pending && got.contains("not ported yet")))
                    {
                        if std::env::var_os("VARDE_SHOW_PENDING").is_some() {
                            println!("pending {name}: {}", got.lines().next().unwrap_or(""));
                        }
                        pending.push(name.clone());
                    } else if got != want && failure.is_none() {
                        let g: Vec<&str> = got.lines().collect();
                        let w: Vec<&str> = want.lines().collect();
                        let i = (0..g.len().max(w.len()))
                            .find(|&i| g.get(i) != w.get(i))
                            .unwrap_or(0);
                        failure = Some(format!(
                            "{name}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
                            i + 1,
                            g.get(i).unwrap_or(&"<missing>"),
                            w.get(i).unwrap_or(&"<missing>")
                        ));
                    }
                }
                (a, failure, pending)
            })
        })
        .collect();
    let mut all = Vec::new();
    let mut failures = Vec::new();
    let mut pending_all = Vec::new();
    for h in handles {
        let (a, failure, pending) = h.join().unwrap();
        all.extend(a);
        failures.extend(failure);
        pending_all.extend(pending);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    (all, pending_all)
}

/// The words of the V10.6 parts. A source that Varde cannot compile yet
/// must contain one, as a whole word (not inside another word).
pub const V10_6_WORDS: [&str; 11] = [
    "app",
    "tjeneste",
    "kompilator",
    "async",
    "await",
    "spawn",
    "@tilstand",
    "service",
    "message",
    "compiler",
    "@state",
];

/// Whether `word` occurs in `src` and is not part of a longer word.
pub fn uses_word(src: &str, word: &str) -> bool {
    src.match_indices(word).any(|(at, _)| {
        let before = src[..at].chars().next_back();
        let after = src[at + word.len()..].chars().next();
        let inside = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        !inside(before) && !inside(after)
    })
}

pub fn uses_a_v10_6_part(src: &str) -> bool {
    V10_6_WORDS.iter().any(|w| uses_word(src, w))
}
