// SPDX-License-Identifier: Apache-2.0
//! V2 acceptance tests for `varde fmt`.

use std::path::Path;
use varde_syntax::fmt::{Keywords, format, shape};
use varde_syntax::{lex, parse};

/// Every `.varde` file in the repository's examples and run tests.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for dir in ["examples", "tests/run"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "varde") {
                let name = path.display().to_string();
                found.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    assert!(found.len() >= 26, "only {} sources", found.len());
    found
}

fn comments(src: &str) -> Vec<String> {
    let lexed = lex(src).unwrap();
    lexed
        .comments
        .iter()
        .map(|s| src[s.start..s.end].trim_end().to_string())
        .collect()
}

#[test]
fn stable_on_all_examples() {
    for (name, src) in sources() {
        let out = format(&src, Keywords::Keep).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(
            shape(&parse(&out).unwrap()),
            shape(&parse(&src).unwrap()),
            "{name}"
        );
        assert_eq!(
            format(&out, Keywords::Keep).unwrap(),
            out,
            "{name}: not idempotent"
        );
        // The repository itself is kept formatted (`just check` enforces it).
        assert_eq!(out, src, "{name} is not formatted");
    }
}

#[test]
fn keeps_comments() {
    let dense =
        "// a\n/// b\nfn f() { /* c */ // d\n    let x = /* e */ 1 // f\n    /* g\n  h */\n}\n// i";
    for (name, src) in sources()
        .into_iter()
        .chain([("dense".into(), dense.into())])
    {
        let out = format(&src, Keywords::Keep).unwrap();
        let (before, after) = (comments(&src), comments(&out));
        assert!(
            !before.is_empty() || name.contains("teller"),
            "{name} has no comments"
        );
        assert_eq!(before, after, "{name}");
    }
}

#[test]
fn keyword_modes_round_trip_on_all_examples() {
    let mut switched = 0;
    for (name, src) in sources() {
        let norsk = match format(&src, Keywords::Norwegian) {
            Ok(text) => text,
            // A name that is a Norwegian keyword: refusing is the right answer.
            Err(e) if e[0].message.contains("is a keyword in Norwegian mode") => continue,
            Err(e) => panic!("{name}: {e:?}"),
        };
        switched += 1;
        assert!(norsk.starts_with("#språk norsk\n"), "{name}");
        let english = format(&norsk, Keywords::English).unwrap();
        assert_eq!(
            shape(&parse(&english).unwrap()),
            shape(&parse(&src).unwrap()),
            "{name}"
        );
        assert_eq!(
            format(&english, Keywords::Norwegian).unwrap(),
            norsk,
            "{name}"
        );
    }
    assert!(switched >= 15, "only {switched} examples could switch mode");
}

#[test]
fn cli_fmt_check_and_write() {
    let dir = std::env::temp_dir().join(format!("varde-fmt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.varde");
    std::fs::write(&file, "fn  main( ){print(\"hei\")}\n").unwrap();
    let varde = env!("CARGO_BIN_EXE_varde");
    let run = |args: &[&str]| {
        std::process::Command::new(varde)
            .args(args)
            .arg(&file)
            .env_remove("VARDE_LANG")
            .output()
            .unwrap()
    };
    let check = run(&["fmt", "--check"]);
    assert!(!check.status.success());
    assert!(String::from_utf8_lossy(&check.stderr).contains("is not formatted"));
    assert!(run(&["fmt"]).status.success());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "fn main() { print(\"hei\") }\n"
    );
    assert!(run(&["fmt", "--check"]).status.success());
    assert!(run(&["fmt", "--norsk"]).status.success());
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("#språk norsk\nfunksjon main()")
    );
    std::fs::write(&file, "fn main( {\n").unwrap();
    let broken = run(&["fmt"]);
    assert!(!broken.status.success());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "fn main( {\n",
        "file with errors was changed"
    );
    let checked = run(&["check"]);
    assert!(String::from_utf8_lossy(&checked.stderr).starts_with("error[E0100]"));
    std::fs::remove_dir_all(&dir).unwrap();
}
