// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V12.11: `varde check` and `varde fmt` on folders, and `check --json`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use varde_cli::json::Json;

const GOOD: &str = "fn main() {\n    print(\"a\")\n}\n";
const UNFORMATTED: &str = "fn  main( ) {\nprint( \"b\" )\n}\n";
const BAD: &str = "fn main() {\n    let x: Int = \"tekst\"\n}\n";

/// A folder with three files and a nested one; `bad.varde` has a type error.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("varde-folders-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    std::fs::write(dir.join("a.varde"), GOOD).unwrap();
    std::fs::write(dir.join("sub/bad.varde"), BAD).unwrap();
    std::fs::write(dir.join("sub/c.varde"), UNFORMATTED).unwrap();
    // Not looked at: hidden folders and other file types.
    std::fs::write(dir.join(".hidden/broken.varde"), "fn (").unwrap();
    std::fs::write(dir.join("notes.txt"), "fn (").unwrap();
    dir
}

fn varde(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn expand_sources_walks_a_folder_in_name_order() {
    let dir = project("expand");
    let files = varde_cli::expand_sources(&[path(&dir)]).unwrap();
    let names: Vec<String> = files
        .iter()
        .map(|f| {
            f.strip_prefix(path(&dir))
                .unwrap()
                .trim_start_matches('/')
                .to_string()
        })
        .collect();
    assert_eq!(names, ["a.varde", "sub/bad.varde", "sub/c.varde"]);
    // A file stands for itself; a missing path is an error.
    let one = dir.join("a.varde");
    assert_eq!(
        varde_cli::expand_sources(&[path(&one)]).unwrap(),
        [path(&one)]
    );
    let missing = dir.join("nope");
    assert!(varde_cli::expand_sources(&[path(&missing)]).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn check_reads_every_file_of_a_folder_and_fails_on_the_one_with_an_error() {
    let dir = project("check");
    let out = varde(&["check", path(&dir)]);
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("bad.varde:2:"), "{err}");
    assert_eq!(err.matches("error[").count(), 1, "{err}");
    // The clean files alone pass.
    let ok = varde(&[
        "check",
        path(&dir.join("a.varde")),
        path(&dir.join("sub/c.varde")),
    ]);
    assert!(ok.status.success(), "{}", text(&ok.stderr));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn check_json_prints_one_array_with_file_line_column_code_and_message() {
    let dir = project("json");
    let out = varde(&["check", "--json", path(&dir)]);
    assert_eq!(out.status.code(), Some(1));
    let json = Json::parse(&text(&out.stdout)).unwrap();
    let items = json.arr().unwrap();
    assert_eq!(items.len(), 1);
    let d = &items[0];
    assert!(
        d.get("file")
            .and_then(Json::str)
            .unwrap()
            .ends_with("sub/bad.varde")
    );
    assert_eq!(d.get("line").and_then(Json::int), Some(2));
    assert!(d.get("column").and_then(Json::int).unwrap() >= 1);
    let code = d.get("code").and_then(Json::str).unwrap();
    assert!(code.starts_with('E') && code.len() == 5, "{code}");
    assert!(!d.get("message").and_then(Json::str).unwrap().is_empty());
    // The Norwegian message is a different text with the same code.
    let no = varde(&["--lang", "no", "check", "--json", path(&dir)]);
    let no_json = Json::parse(&text(&no.stdout)).unwrap();
    let n = &no_json.arr().unwrap()[0];
    assert_eq!(n.get("code").and_then(Json::str), Some(code));
    assert_ne!(n.get("message"), d.get("message"));
    // A clean run is an empty array and exit code 0.
    let clean = varde(&["check", "--json", path(&dir.join("a.varde"))]);
    assert!(clean.status.success());
    assert_eq!(text(&clean.stdout).trim(), "[]");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn fmt_check_on_a_folder_names_the_unformatted_file_and_fmt_fixes_it() {
    let dir = project("fmt");
    // `bad.varde` is formatted already; `c.varde` is not.
    let check = varde(&["fmt", "--check", path(&dir)]);
    assert_eq!(check.status.code(), Some(1));
    let err = text(&check.stderr);
    assert!(err.contains("c.varde") && !err.contains("a.varde"), "{err}");
    assert_eq!(
        std::fs::read_to_string(dir.join("sub/c.varde")).unwrap(),
        UNFORMATTED
    );
    let fix = varde(&["fmt", path(&dir)]);
    assert!(fix.status.success(), "{}", text(&fix.stderr));
    assert_ne!(
        std::fs::read_to_string(dir.join("sub/c.varde")).unwrap(),
        UNFORMATTED
    );
    assert!(varde(&["fmt", "--check", path(&dir)]).status.success());
    // The hidden folder was never touched.
    assert_eq!(
        std::fs::read_to_string(dir.join(".hidden/broken.varde")).unwrap(),
        "fn ("
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn bad_arguments_are_refused() {
    assert!(!varde(&["check", "--json"]).status.success());
    assert!(!varde(&["check", "--nope", "x.varde"]).status.success());
    let out = varde(&["check", "/no/such/folder"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("no such file or folder"));
}
