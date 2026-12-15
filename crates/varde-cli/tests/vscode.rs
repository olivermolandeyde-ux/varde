// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V12.10: the VS Code extension in `editors/vscode/`.
//!
//! VS Code is not available to the tests, so they check what can be checked:
//! the files exist and parse, the manifest points at files that exist and at
//! the commands the extension starts, and the colour grammar names exactly the
//! words of the lexer.

use std::collections::BTreeSet;
use std::path::PathBuf;

use varde_cli::json::Json;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../editors/vscode")
}

fn read_json(name: &str) -> Json {
    let text = std::fs::read_to_string(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    Json::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The words of a pattern like `\b(a|b|c)\b`.
fn words_of(pattern: &str) -> BTreeSet<String> {
    let inner = pattern
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(inner, _)| inner)
        .unwrap();
    inner.split('|').map(str::to_string).collect()
}

fn repo(grammar: &Json, name: &str) -> String {
    grammar
        .get("repository")
        .and_then(|r| r.get(name))
        .and_then(|p| p.get("match"))
        .and_then(Json::str)
        .unwrap_or_else(|| panic!("no pattern {name}"))
        .to_string()
}

#[test]
fn the_grammar_names_exactly_the_reserved_words_of_the_lexer() {
    let grammar = read_json("syntaxes/varde.tmLanguage.json");
    let mut coloured = words_of(&repo(&grammar, "keywords"));
    coloured.extend(words_of(&repo(&grammar, "constants")));
    let lexer: BTreeSet<String> = varde_syntax::reserved_words()
        .into_iter()
        .map(str::to_string)
        .collect();
    let missing: Vec<_> = lexer.difference(&coloured).collect();
    let stale: Vec<_> = coloured.difference(&lexer).collect();
    assert!(missing.is_empty(), "words the grammar lacks: {missing:?}");
    assert!(stale.is_empty(), "words the lexer does not have: {stale:?}");
    // The constants are the three values, in both languages.
    let constants = words_of(&repo(&grammar, "constants"));
    let want: BTreeSet<String> = ["true", "false", "nil", "sann", "usann", "ingen"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(constants, want);
}

#[test]
fn the_contextual_words_of_the_grammar_are_the_parsers() {
    let grammar = read_json("syntaxes/varde.tmLanguage.json");
    let source = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../varde-syntax/src/parser.rs"),
    )
    .unwrap();
    for word in words_of(&repo(&grammar, "contextual")) {
        assert!(source.contains(&format!("\"{word}\"")), "{word}");
    }
}

#[test]
fn the_manifest_points_at_files_that_exist_and_at_the_right_commands() {
    let manifest = read_json("package.json");
    let main = manifest.get("main").and_then(Json::str).unwrap();
    assert!(dir().join(main).is_file(), "{main}");
    let contributes = manifest.get("contributes").unwrap();
    let language = &contributes.get("languages").and_then(Json::arr).unwrap()[0];
    assert_eq!(language.get("id").and_then(Json::str), Some("varde"));
    let configuration = language.get("configuration").and_then(Json::str).unwrap();
    assert!(dir().join(configuration).is_file());
    let grammar = &contributes.get("grammars").and_then(Json::arr).unwrap()[0];
    assert_eq!(grammar.get("language").and_then(Json::str), Some("varde"));
    assert_eq!(
        grammar.get("scopeName").and_then(Json::str),
        read_json("syntaxes/varde.tmLanguage.json")
            .get("scopeName")
            .and_then(Json::str)
    );
    assert!(
        dir()
            .join(grammar.get("path").and_then(Json::str).unwrap())
            .is_file()
    );
    let debugger = &contributes.get("debuggers").and_then(Json::arr).unwrap()[0];
    assert_eq!(debugger.get("type").and_then(Json::str), Some("varde"));
    // The activation events cover the language and debugging.
    let events: Vec<_> = manifest
        .get("activationEvents")
        .and_then(Json::arr)
        .unwrap()
        .iter()
        .filter_map(Json::str)
        .collect();
    assert!(events.contains(&"onLanguage:varde") && events.contains(&"onDebug"));
    // The extension starts the two servers the command line has.
    let code = std::fs::read_to_string(dir().join(main)).unwrap();
    for sub in [
        "\"lsp\"",
        "\"dap\"",
        "registerDebugAdapterDescriptorFactory(\"varde\"",
    ] {
        assert!(code.contains(sub), "{sub}");
    }
    assert!(
        manifest
            .get("dependencies")
            .and_then(|d| d.get("vscode-languageclient"))
            .is_some()
    );
}

#[test]
fn the_commands_the_extension_starts_exist() {
    let exe = env!("CARGO_BIN_EXE_varde");
    for command in ["lsp", "dap"] {
        // With the input closed, both servers end at once and cleanly.
        let status = std::process::Command::new(exe)
            .args(["--lang", "en", command])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{command}");
    }
}

#[test]
fn the_language_configuration_and_grammar_are_valid_json_with_the_comment_forms() {
    let config = read_json("language-configuration.json");
    let comments = config.get("comments").unwrap();
    assert_eq!(comments.get("lineComment").and_then(Json::str), Some("//"));
    assert_eq!(
        comments
            .get("blockComment")
            .and_then(Json::arr)
            .unwrap()
            .len(),
        2
    );
}
