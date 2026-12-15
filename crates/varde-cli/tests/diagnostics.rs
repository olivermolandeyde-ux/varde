// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Diagnostics: codes, both languages and the source excerpt.

use varde_syntax::{Lang, parse};

#[test]
fn report_shows_code_position_and_marker() {
    let src = "fn main() {\n    let blåbær = 1 §\n}\n";
    let d = parse(src).unwrap_err();
    assert_eq!(
        d.report("a.varde", src, Lang::English),
        "error[E0001]: unexpected character '§'\n --> a.varde:2:20\n  |\n2 |     let blåbær = 1 §\n  |                    ^\n"
    );
    assert_eq!(
        d.report("a.varde", src, Lang::Norwegian),
        "feil[E0001]: uventet tegn '§'\n --> a.varde:2:20\n  |\n2 |     let blåbær = 1 §\n  |                    ^\n"
    );
}

#[test]
fn every_checker_message_is_in_the_catalogue() {
    let programs = [
        "",
        "fn main() {}\nfn main() {}",
        "fn main() { let a = [1]\nlet b = a[\"x\"] }",
        "fn main() { print() }",
        "fn main() { skriv(\"a\") }",
        "fn main() { main(\"a\") }",
        "import a\nfn main() {}",
        "fn main() { let a: Int = \"x\" }",
        // Valid, but not lowered yet (E0294).
        "async fn g() -> Int { 1 }\nasync fn f() { while (await g()) > 5 { } }\napp A { vis { Kolonne { Knapp(\"x\") { await f() } } } }",
        "struct S {\n    var n: Int\n    fn f() -> Int { n }\n}\nfn main() {\n    let s = S(n: 1)\n    let g = s.f\n    print(\"\\(g())\")\n}\n",
    ];
    for src in programs {
        for d in varde_cli::compile(src).unwrap_err() {
            let entry = varde_syntax::messages::lookup(&d.message);
            assert!(
                entry.complete,
                "{src:?}: {:?} has no translation",
                d.message
            );
            assert_ne!(d.text(Lang::Norwegian), d.message, "{src:?}");
        }
    }
}

#[test]
fn cli_prints_in_the_chosen_language() {
    let file = std::env::temp_dir().join(format!("varde-diag-{}.varde", std::process::id()));
    std::fs::write(&file, "fn main() {\n    skriv(\"æ\")\n}\n").unwrap();
    let run = |args: &[&str], env: Option<&str>| {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_varde"));
        cmd.args(args).arg(&file).env_remove("VARDE_LANG");
        if let Some(lang) = env {
            cmd.env("VARDE_LANG", lang);
        }
        let out = cmd.output().unwrap();
        assert!(!out.status.success());
        String::from_utf8(out.stderr).unwrap()
    };
    let en = run(&["run"], None);
    let no = run(&["run", "--lang", "no"], None);
    let no_env = run(&["run"], Some("no"));
    std::fs::remove_file(&file).unwrap();
    assert!(
        en.starts_with("error[E1042]: unknown name 'skriv'\n"),
        "{en}"
    );
    assert!(no.starts_with("feil[E1042]: ukjent navn 'skriv'\n"), "{no}");
    assert_eq!(no, no_env);
    assert!(no.contains("--> "), "{no}");
}

/// The code table in docs/spec.md §14, as it should be.
fn code_table() -> String {
    let mut rows: Vec<(&str, &str, &str)> = varde_syntax::messages::catalogue().collect();
    rows.sort();
    let cell = |t: &str| t.replace("{}", "…").replace('|', "\\|");
    let mut table = String::from("| Code | English | Norsk |\n|---|---|---|\n");
    for (code, en, no) in rows {
        table.push_str(&format!("| {code} | {} | {} |\n", cell(en), cell(no)));
    }
    table
}

/// The spec with its code table replaced by `table`.
fn with_table(spec: &str, table: &str) -> String {
    let start = spec
        .find("| Code | English | Norsk |\n")
        .expect("code table in spec");
    let rest = &spec[start..];
    let len: usize = rest
        .lines()
        .take_while(|l| l.starts_with('|'))
        .map(|l| l.len() + 1)
        .sum();
    format!("{}{table}{}", &spec[..start], &spec[start + len..])
}

/// `VARDE_WRITE_CODES=1 cargo test -p varde-cli --test diagnostics` rewrites
/// the table after adding a message; otherwise the test checks it.
#[test]
fn spec_lists_every_code_in_the_catalogue() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/spec.md");
    let spec = std::fs::read_to_string(path).unwrap();
    let wanted = with_table(&spec, &code_table());
    if std::env::var("VARDE_WRITE_CODES").is_ok() {
        std::fs::write(path, &wanted).unwrap();
        return;
    }
    assert!(varde_syntax::messages::catalogue().count() >= 170);
    assert!(
        spec == wanted,
        "docs/spec.md §14 is out of date; run: VARDE_WRITE_CODES=1 cargo test -p varde-cli --test diagnostics"
    );
}

#[test]
fn norwegian_and_english_with_suggestion() {
    let src = "fn f() {\n    lett x = 1\n}\n";
    let d = parse(src).unwrap_err();
    let en = d.report("a.varde", src, Lang::English);
    let no = d.report("a.varde", src, Lang::Norwegian);
    assert!(
        en.starts_with("error[E0123]: unknown word 'lett'; did you mean 'let'?\n"),
        "{en}"
    );
    assert!(en.ends_with("= help: write `let` instead\n"), "{en}");
    assert!(
        no.starts_with("feil[E0123]: ukjent ord 'lett'; mente du 'let'?\n"),
        "{no}"
    );
    assert!(no.ends_with("= forslag: skriv `let` i stedet\n"), "{no}");
}

#[test]
fn long_lines_are_cut_and_control_characters_hidden() {
    let src = format!("fn f() {{ {} § }}\n", "a + ".repeat(10_000));
    let d = parse(&src).unwrap_err();
    let report = d.report("a.varde", &src, Lang::English);
    assert!(report.len() < 600, "{} bytes", report.len());
    let lines: Vec<&str> = report.lines().collect();
    // The marker still points at the '§'.
    let marker = lines[4].find('^').unwrap();
    let excerpt = lines[3];
    let at = excerpt.char_indices().position(|(_, c)| c == '§').unwrap();
    assert_eq!(lines[4][..marker].chars().count(), at, "{report}");
    let tab_nul = "fn f() {\n\tlet a = \0 §\n}\n";
    let report = parse(tab_nul)
        .unwrap_err()
        .report("a.varde", tab_nul, Lang::English);
    assert!(
        !report.contains('\0') && !report.contains('\t'),
        "{report:?}"
    );
}
