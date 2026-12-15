// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.2 integration tests for the Varde-written lexer, SourceMap and
//! diagnostic catalogue. The Varde code is compiled by stage0 and run on
//! `varde-wasm` through the mock host; Rust only builds the driver and checks
//! its output.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_package() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "varde-lexer-v10-2-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).expect("temp package");
    path
}

fn copy_compiler(package: &Path) {
    for entry in std::fs::read_dir(root().join("compiler")).expect("compiler/") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "varde") {
            std::fs::copy(&path, package.join(path.file_name().unwrap())).expect("copy compiler");
        }
    }
}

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

fn hex(text: &str) -> String {
    let mut out = String::new();
    for b in text.as_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn run_main(body: &str, fuel: u64) -> String {
    let package = temp_package();
    copy_compiler(&package);
    let main =
        format!("// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {{\n{body}\n}}\n");
    std::fs::write(package.join("main.varde"), main).expect("write driver");
    let wasm = varde_cli::package::compile(&package, None).unwrap_or_else(|errors| {
        panic!(
            "the V10.2 test driver does not compile:\n{}",
            errors.join("\n")
        )
    });
    let (before, result) = varde_host_mock::run_logged(&wasm, fuel);
    std::fs::remove_dir_all(package).ok();
    match result {
        Ok(output) => output.log,
        Err(error) => panic!("the driver failed: {error}\nlog before the failure:\n{before}"),
    }
}

fn envelope(package: &str, files: &[(&str, &str)]) -> String {
    let mut out = format!("VARDESRC/1\n{} {}\n{}", package.len(), files.len(), package);
    for (path, source) in files {
        out.push_str(&format!(
            "{} {}\n{}{}",
            path.len(),
            source.len(),
            path,
            source
        ));
    }
    out
}

fn case(name: &str, call: &str) -> String {
    format!(
        "    print({})\n    {call}\n",
        varde_string(&format!("CASE|{name}"))
    )
}

fn line_with<'a>(log: &'a str, prefix: &str) -> &'a str {
    log.lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("missing line {prefix:?} in:\n{log}"))
}

#[test]
fn source_map_reads_raw_and_multi_file_envelopes() {
    let raw = "fn main() {}\n";
    let multi = envelope(
        "pkg",
        &[
            ("src/a.varde", "fn a() {}\n"),
            ("src/b.varde", "fn b() { § }\n"),
        ],
    );
    let mut body = String::new();
    body.push_str(&case(
        "raw",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string(raw)
        ),
    ));
    body.push_str(&case(
        "multi",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string(&multi)
        ),
    ));
    body.push_str(&case(
        "reports",
        &format!(
            "dump_source_map_reports(source_map_from_text({}), \"no\")",
            varde_string(&multi)
        ),
    ));
    let log = run_main(&body, 1_000_000_000);

    assert_eq!(line_with(&log, "SM|"), format!("SM|{}|1", hex("<input>")));
    assert!(log.contains(&format!("SF|{}|{}|0,13,", hex("<input>"), hex(raw))));
    assert!(log.contains("\nSM|706b67|2\n"), "{log}");
    assert!(log.contains(&format!(
        "SF|{}|{}|0,10,",
        hex("src/a.varde"),
        hex("fn a() {}\n")
    )));
    assert!(log.contains(&format!(
        "SF|{}|{}|0,14,",
        hex("src/b.varde"),
        hex("fn b() { § }\n")
    )));
    assert!(log.contains("REPORT|E0001"));
    assert!(log.contains(
        "feil[E0001]: uventet tegn '§'\n --> src/b.varde:1:10\n  |\n1 | fn b() { § }\n  |          ^"
    ));
}

#[test]
fn source_map_rejects_malformed_envelopes_without_panicking() {
    let good = envelope("pkg", &[("src", "abc")]);
    let mut bad_utf8 = b"VARDESRC/1\n3 1\npkg3 1\nsrc".to_vec();
    bad_utf8.push(0xFF);
    let bytes = bad_utf8
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let mut body = String::new();
    body.push_str(&case(
        "header",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string("VARDESRC/2\n3 1\npkg")
        ),
    ));
    body.push_str(&case(
        "length",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string("VARDESRC/1\nx 1\npkg")
        ),
    ));
    body.push_str(&case(
        "truncated",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string(&good[..good.len() - 1])
        ),
    ));
    body.push_str(&case(
        "trailing",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string(&format!("{good}x"))
        ),
    ));
    body.push_str(&case(
        "duplicate",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string(&envelope("pkg", &[("a.varde", "x"), ("a.varde", "y")]))
        ),
    ));
    body.push_str(&case(
        "empty",
        &format!(
            "dump_source_map(source_map_from_text({}))",
            varde_string("VARDESRC/1\n3 0\npkg")
        ),
    ));
    body.push_str(&case(
        "invalid_utf8",
        &format!("dump_source_map(source_map_from_bytes([{bytes}]))"),
    ));
    let log = run_main(&body, 1_000_000_000);

    assert!(log.contains("SMERR|E0020|0|11|"), "{log}");
    assert!(log.contains("SMERR|E0021|11|12|"), "{log}");
    assert!(log.contains("SMERR|E0022|"), "{log}");
    assert!(log.contains("SMERR|E0025|34|41|"), "{log}");
    assert!(log.contains("612e7661726465"), "{log}");
    assert!(log.contains("SMERR|E0024|"), "{log}");
    assert!(log.contains("SMERR|E0023|"), "{log}");
}

#[test]
fn diagnostic_catalogue_has_both_languages() {
    let codes: &[(&str, &str)] = &[
        ("E0001", "§"),
        ("E0002", ""),
        ("E0003", ""),
        ("E0004", ""),
        ("E0005", ""),
        ("E0006", ""),
        ("E0007", ""),
        ("E0008", ""),
        ("E0009", ""),
        ("E0010", ""),
        ("E0011", ""),
        ("E0012", ""),
        ("E0013", ""),
        ("E0014", ""),
        ("E0015", "abc"),
        ("E0126", ""),
        ("E0020", ""),
        ("E0021", ""),
        ("E0022", ""),
        ("E0023", ""),
        ("E0024", ""),
        ("E0025", "a.varde"),
        ("E0026", ""),
    ];
    let mut body = String::new();
    for (code, detail) in codes {
        body.push_str(&format!(
            "    diagnostic_dump({}, {})\n",
            varde_string(code),
            varde_string(detail)
        ));
    }
    let log = run_main(&body, 1_000_000_000);
    for (code, _) in codes {
        let en = line_with(&log, &format!("D|{code}|en|"));
        let no = line_with(&log, &format!("D|{code}|no|"));
        assert_eq!(en.splitn(4, '|').count(), 4, "{en}");
        assert_eq!(no.splitn(4, '|').count(), 4, "{no}");
        assert_ne!(en, no, "{code} is not translated");
        assert!(!en.contains("unknown diagnostic code"), "{en}");
    }
    assert!(log.contains("D|E0001|en|unexpected character '§'"));
    assert!(log.contains("D|E0001|no|uventet tegn '§'"));
    assert!(log.contains(
        "D|E0012|en|unknown escape in string; use \\n, \\t, \\r, \\0, \\\\, \\\", \\u{...} or \\(...)"
    ));
    assert!(log.contains(
        "D|E0012|no|ukjent escape-tegn i strengen; bruk \\n, \\t, \\r, \\0, \\\\, \\\", \\u{...} eller \\(...)"
    ));
    assert!(log.contains("D|E0025|no|kildekonvolutten har samme filsti to ganger: 'a.varde'"));
}

#[test]
fn lexer_numbers_keep_spelling_and_reject_integer_overflow() {
    let input = "0 42 1_000 0xff 0b1010 0o17 3.14 1e9 2.5e-3 1_2.3_4e+5_6 \
                 18446744073709551615 18446744073709551616 \
                 0xffffffffffffffff 0x10000000000000000 0x";
    let body = format!("    dump(lex({}))\n", varde_string(input));
    let log = run_main(&body, 1_000_000_000);

    // Decimal, prefixed integers, decimals and exponents all keep their
    // normalized spelling. Parsing to u64/f64 is V10.3 (D77).
    for token in [
        "I:30|0|1",
        "I:3432|2|4",
        "I:31303030|5|10",
        "I:30786666|11|15",
        "I:306231303130|16|22",
        "I:306f3137|23|27",
        "F:332e3134|28|32",
        "F:316539|33|36",
        "F:322e35652d33|37|43",
        "F:31322e3334652b3536|44|56",
        "I:3138343436373434303733373039353531363135|57|77",
        "I:307866666666666666666666666666666666|99|117",
    ] {
        assert!(
            log.contains(&format!("TOK|{token}|")),
            "missing {token} in:\n{log}"
        );
    }
    assert_eq!(
        log.lines()
            .filter(|line| line.starts_with("ERR|E0008|"))
            .count(),
        2,
        "{log}"
    );
    assert!(log.contains("ERR|E0008|78|98|"), "{log}");
    assert!(log.contains("ERR|E0008|118|137|"), "{log}");
    assert!(log.contains("ERR|E0007|138|140|"), "{log}");
}

#[test]
fn lexer_handles_multibyte_unknown_escape() {
    // Regression for the fuzz seed 99 failure: a backslash before a
    // multi-byte character must skip the whole character, not just its lead
    // byte. Skipping one byte left a lone continuation byte in the string and
    // `String.fraBytes` trapped.
    let input = "Z\n名_0x0>a?0b^{ 0>\"\\å名{,<>\"\\;名//let0språk+";
    let body = format!("    dump(lex({}))\n", varde_string(input));
    let log = run_main(&body, 1_000_000_000);
    assert!(log.contains("E0012"), "{log}");
    assert!(log.contains("TOK|Z|"), "{log}");
}

#[test]
fn lexer_fuzz_is_deterministic_and_keeps_invariants() {
    let body = "    if !fuzz(1000) { print(\"FUZZ|STOPP\") }\n";
    let first = run_main(body, 20_000_000_000);
    let second = run_main(body, 20_000_000_000);
    assert_eq!(first, second, "fuzzing must be reproducible");
    assert!(first.contains("FUZZ|OK|iterations=1000"), "{first}");
    assert!(!first.contains("FUZZ|FAIL"), "{first}");
    assert_eq!(
        first
            .lines()
            .filter(|line| line.starts_with("FUZZ|seed="))
            .count(),
        1000
    );
}
