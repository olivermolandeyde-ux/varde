// SPDX-License-Identifier: Apache-2.0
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
        "fn print() {}\nfn main() {}",
        "fn main() { print() }",
        "fn main() { skriv(\"a\") }",
        "fn main() { main(\"a\") }",
        "import a\nfn main() {}",
        "struct S {}\nfn main() {}",
        "fn main() { let a = 1 }",
        "fn main() { print(\"\\(1)\") }",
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
        en.starts_with("error[E0205]: unknown function 'skriv'\n"),
        "{en}"
    );
    assert!(
        no.starts_with("feil[E0205]: ukjent funksjon 'skriv'\n"),
        "{no}"
    );
    assert_eq!(no, no_env);
    assert!(no.contains("--> "), "{no}");
}

#[test]
fn spec_lists_every_code_in_the_catalogue() {
    let spec = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/spec.md"))
        .unwrap();
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../varde-syntax/src/messages.rs"
    ))
    .unwrap();
    let mut codes = 0;
    for part in source.split("\"E").skip(1) {
        let code = format!("E{}", &part[..4]);
        if code[1..].chars().all(|c| c.is_ascii_digit()) && code != "E0000" {
            codes += 1;
            assert!(
                spec.contains(&format!("| {code} |")),
                "{code} missing from docs/spec.md §14"
            );
        }
    }
    assert!(codes >= 60, "found only {codes} codes");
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
