// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.2: the Varde lexer is compared with the Rust lexer by compiling a
//! small Varde driver with stage0 and running it on `varde-wasm`.
//!
//! The driver contains the input sources as Varde string literals. The Rust
//! side builds the expected canonical token dump from `varde_syntax::lex_all`.
//! Nothing in this test lets Rust lex on behalf of the Varde implementation.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use varde_syntax::{StrPiece, TokenKind};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_package() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "varde-lexer-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("temp package");
    root
}

fn copy_compiler(package: &Path) {
    for entry in std::fs::read_dir(root().join("compiler")).expect("compiler/") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "varde") {
            let name = path.file_name().unwrap();
            std::fs::copy(&path, package.join(name)).expect("copy compiler file");
        }
    }
}

fn corpus() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for dir in ["examples", "tests/parse/ok", "tests/parse/err", "tests/run"] {
        let path = root().join(dir);
        let entries = std::fs::read_dir(&path).unwrap_or_else(|_| panic!("{dir}/"));
        for entry in entries {
            let path = entry.expect("entry").path();
            if path.extension().is_none_or(|e| e != "varde") {
                continue;
            }
            let name = format!("{dir}/{}", path.file_name().unwrap().to_string_lossy());
            let text = std::fs::read_to_string(&path).expect("readable source");
            found.push((name, text));
        }
    }
    found.sort();
    // Synthetic cases cover boundaries that the repository corpus does not.
    // They go through the same Rust oracle and Varde lexer as the files.
    for (name, source) in [
        (
            "synthetic/numeric_boundaries",
            "0 1_000 0xff 0b1010 0o17 3.14 1e9 2.5e-3 1_2.3_4e+5_6 18446744073709551615 18446744073709551616 0xffffffffffffffff 0x10000000000000000 0x",
        ),
        (
            "synthetic/multibyte_unknown_escape",
            "Z\n名_0x0>a?0b^{ 0>\"\\å名{,<>\"\\;名//let0språk+",
        ),
        (
            "synthetic/envelope_as_source",
            "VARDESRC/1\n3 1\npkg3 6\nsrcabc",
        ),
        (
            "synthetic/comments_and_directive",
            "#språk norsk // kommentar\n/* a /* b */ c */ hvis sann {\n    名(\"\\u{1F600}\")\n}\n",
        ),
    ] {
        found.push((name.to_string(), source.to_string()));
    }
    // Over 50 errors: the lexer stops after the 51st, like Rust's
    // `lex_all`, and reports nothing more (D97, V10.3.2).
    found.push((
        "synthetic/error_limit".to_string(),
        format!("{}x § y", "§ ".repeat(55)),
    ));
    // `lex` is the V10.2 contract without float values (D96): a float
    // above the largest finite value is a Float token there, while Rust's
    // `lex_all` gives E0006. Sources where Rust gives E0006 are therefore
    // outside this test; `lexer_with_number_pass_matches_rust_lex_all`
    // (numbers_varde.rs) runs them through `lex_values` against `lex_all`
    // (D105).
    found.retain(|(_, source)| {
        let (_, errors) = varde_syntax::lex_all(source);
        !errors.iter().any(|e| e.code() == "E0006")
    });
    found
}

/// A Varde string literal for arbitrary source text. The lexer test only
/// needs the escapes the language itself supports.
fn varde_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:X}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn driver(cases: &[(String, String)]) -> String {
    let mut out = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n");
    for (name, source) in cases {
        out.push_str(&format!(
            "    print(\"--- {}\")\n    dump(lex({}))\n",
            name.replace('"', ""),
            varde_string(source)
        ));
    }
    out.push_str("}\n");
    out
}

fn hex(text: &str) -> String {
    let mut out = String::new();
    for b in text.as_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// V10.2 keeps the literal spelling (without `_`) in the token; parsing a
/// number to its value belongs to V10.3. The Rust oracle therefore compares
/// the same normalized source spelling instead of its parsed `u64`/`f64`.
fn number_spelling(src: &str, start: usize, end: usize) -> String {
    src[start..end].chars().filter(|c| *c != '_').collect()
}

fn sections(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut name: Option<String> = None;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("--- ") {
            if let Some(previous) = name.take() {
                out.push((previous, std::mem::take(&mut lines)));
            }
            name = Some(rest.to_string());
        } else if name.is_some() {
            lines.push(line.to_string());
        }
    }
    if let Some(previous) = name {
        out.push((previous, lines));
    }
    out
}

fn expected_dump(src: &str) -> String {
    let (lexed, errors) = varde_syntax::lex_all(src);
    let mut out = format!("NORWEGIAN={}\n", if lexed.norwegian { 1 } else { 0 });
    for e in errors {
        out.push_str(&format!(
            "ERR|{}|{}|{}|{}\n",
            e.code(),
            e.span.start,
            e.span.end,
            hex(&e.message)
        ));
    }
    for c in &lexed.comments {
        out.push_str(&format!("CMT|{}|{}\n", c.start, c.end));
    }
    for t in &lexed.tokens {
        let kind = match &t.kind {
            TokenKind::Ident(s) => format!("N:{}", hex(s)),
            TokenKind::Int(_) => {
                format!("I:{}", hex(&number_spelling(src, t.span.start, t.span.end)))
            }
            TokenKind::Float(_) => {
                format!("F:{}", hex(&number_spelling(src, t.span.start, t.span.end)))
            }
            TokenKind::Sym(s) => format!("P:{}", hex(s)),
            TokenKind::Str(parts) => {
                let mut s = String::from("S");
                for p in parts {
                    match p {
                        StrPiece::Text(text) => s.push_str(&format!("|T:{}", hex(text))),
                        StrPiece::Interp(span) => {
                            s.push_str(&format!("|X:{}:{}", span.start, span.end))
                        }
                    }
                }
                s
            }
            TokenKind::Error => "E".to_string(),
            TokenKind::Eof => "Z".to_string(),
        };
        out.push_str(&format!(
            "TOK|{}|{}|{}|{}|{}\n",
            kind,
            t.span.start,
            t.span.end,
            u8::from(t.nl_before),
            u8::from(t.space_before)
        ));
    }
    out
}

#[test]
fn varde_lexer_matches_rust_on_corpus() {
    let mut cases = corpus();
    assert!(
        cases.len() >= 253,
        "lexer corpus is too small: {}",
        cases.len()
    );
    if let Ok(filter) = std::env::var("VARDE_LEXER_CASE") {
        cases.retain(|(name, _)| name.contains(&filter));
        assert!(!cases.is_empty(), "no corpus case matches {filter:?}");
    }

    let package = temp_package();
    copy_compiler(&package);
    std::fs::write(package.join("main.varde"), driver(&cases)).expect("write driver");

    let wasm = varde_cli::package::compile(&package, None).unwrap_or_else(|errors| {
        panic!(
            "the Varde lexer test driver does not compile:\n{}",
            errors.join("\n")
        )
    });
    // The lexer is deliberately written with value arrays and string
    // concatenation, so the example corpus needs more than the host's
    // default app budget. This is a test-driver budget, not a lexer limit.
    let output = varde_host_mock::run_with_fuel(&wasm, 20_000_000_000).expect("the driver runs");
    let mut actual = String::new();
    let mut expected = String::new();
    for (name, source) in &cases {
        expected.push_str(&format!("--- {name}\n"));
        expected.push_str(&expected_dump(source));
        // `dump` ends every line with `\n`, and `print` adds one more.
        expected.push('\n');
    }
    actual.push_str(&output.log);
    if actual != expected {
        let actual_cases = sections(&actual);
        let expected_cases = sections(&expected);
        let mut differences = Vec::new();
        for (name, actual_lines) in &actual_cases {
            let Some((_, expected_lines)) = expected_cases.iter().find(|(n, _)| n == name) else {
                differences.push(format!("{name}: missing from Rust output"));
                continue;
            };
            let count = actual_lines.len().max(expected_lines.len());
            for i in 0..count {
                let a = actual_lines
                    .get(i)
                    .map(String::as_str)
                    .unwrap_or("<missing>");
                let e = expected_lines
                    .get(i)
                    .map(String::as_str)
                    .unwrap_or("<missing>");
                if a != e {
                    differences.push(format!(
                        "{name}:{}
  Varde: {a}
  Rust:  {e}",
                        i + 1
                    ));
                    break;
                }
            }
            if differences.len() >= 20 {
                break;
            }
        }
        for (name, _) in &expected_cases {
            if !actual_cases.iter().any(|(n, _)| n == name) {
                differences.push(format!("{name}: missing from Varde output"));
            }
        }
        panic!(
            "Varde lexer differs from the Rust lexer in {} case(s):\n{}",
            differences.len(),
            differences.join("\n")
        );
    }
    std::fs::remove_dir_all(package).ok();
}
