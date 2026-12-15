// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V8: completion, definition and diagnostics through a real `varde lsp`.

use std::io::Write;
use std::process::{Command, Stdio};

use varde_cli::json::Json;

const VARDE: &str = env!("CARGO_BIN_EXE_varde");
const URI: &str = "file:///tmp/varde-lsp-test.varde";

fn frame(message: String) -> String {
    format!("Content-Length: {}\r\n\r\n{}", message.len(), message)
}

fn request(id: i64, method: &str, params: Json) -> String {
    Json::Obj(vec![
        ("jsonrpc".into(), Json::from("2.0")),
        ("id".into(), Json::from(id)),
        ("method".into(), Json::from(method)),
        ("params".into(), params),
    ])
    .write()
}

fn notification(method: &str, params: Json) -> String {
    Json::Obj(vec![
        ("jsonrpc".into(), Json::from("2.0")),
        ("method".into(), Json::from(method)),
        ("params".into(), params),
    ])
    .write()
}

fn open(text: &str) -> String {
    notification(
        "textDocument/didOpen",
        Json::Obj(vec![(
            "textDocument".into(),
            Json::Obj(vec![
                ("uri".into(), Json::from(URI)),
                ("languageId".into(), Json::from("varde")),
                ("version".into(), Json::from(1i64)),
                ("text".into(), Json::from(text)),
            ]),
        )]),
    )
}

fn change(text: &str, version: i64) -> String {
    notification(
        "textDocument/didChange",
        Json::Obj(vec![
            (
                "textDocument".into(),
                Json::Obj(vec![
                    ("uri".into(), Json::from(URI)),
                    ("version".into(), Json::from(version)),
                ]),
            ),
            (
                "contentChanges".into(),
                Json::Arr(vec![Json::Obj(vec![("text".into(), Json::from(text))])]),
            ),
        ]),
    )
}

fn at(line: i64, character: i64) -> Json {
    Json::Obj(vec![
        (
            "textDocument".into(),
            Json::Obj(vec![("uri".into(), Json::from(URI))]),
        ),
        (
            "position".into(),
            Json::Obj(vec![
                ("line".into(), Json::from(line)),
                ("character".into(), Json::from(character)),
            ]),
        ),
    ])
}

fn run(messages: Vec<String>) -> Vec<Json> {
    let mut child = Command::new(VARDE)
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts varde lsp");
    // Written from a thread: the replies must be read while the requests
    // are still going in, or both pipes fill up.
    let mut stdin = child.stdin.take().expect("stdin");
    let writer = std::thread::spawn(move || {
        for message in messages {
            stdin
                .write_all(frame(message).as_bytes())
                .expect("writes a message");
        }
    });
    let output = child.wait_with_output().expect("the server exits");
    writer.join().expect("the writer finishes");
    assert!(
        output.status.success(),
        "server failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    frames(&output.stdout)
}

fn frames(bytes: &[u8]) -> Vec<Json> {
    let mut messages = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let end = rest
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("a complete header");
        let header = std::str::from_utf8(&rest[..end]).expect("UTF-8 header");
        let length: usize = header
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length:"))
            .expect("Content-Length")
            .trim()
            .parse()
            .expect("a number");
        let start = end + 4;
        let body = &rest[start..start + length];
        messages.push(Json::parse(std::str::from_utf8(body).unwrap()).expect("valid JSON"));
        rest = &rest[start + length..];
    }
    messages
}

fn response(messages: &[Json], id: i64) -> &Json {
    messages
        .iter()
        .find(|message| message.get("id").and_then(Json::int) == Some(id))
        .and_then(|message| message.get("result"))
        .unwrap_or_else(|| panic!("no result for request {id}"))
}

fn shutdown() -> Vec<String> {
    vec![
        request(99, "shutdown", Json::Obj(Vec::new())),
        notification("exit", Json::Obj(Vec::new())),
    ]
}

const PROGRAM: &str = "fn hils(navn: String) -> String {\n    \"Hei, \\(navn)\"\n}\n\nfn main() {\n    hils(\"x\")\n}\n";

#[test]
fn initialize_offers_completion_and_definition() {
    let mut messages = vec![request(
        1,
        "initialize",
        Json::Obj(vec![("processId".into(), Json::Null)]),
    )];
    messages.extend(shutdown());
    let replies = run(messages);
    let capabilities = response(&replies, 1)
        .get("capabilities")
        .expect("capabilities");
    assert_eq!(
        capabilities
            .get("definitionProvider")
            .and_then(Json::as_bool),
        Some(true)
    );
    assert!(capabilities.get("completionProvider").is_some());
    assert_eq!(
        capabilities
            .get("textDocumentSync")
            .and_then(|sync| sync.get("change"))
            .and_then(Json::int),
        Some(1)
    );
}

#[test]
fn completion_answers_from_the_file() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(PROGRAM),
        request(2, "textDocument/completion", at(5, 6)),
        // An empty prefix near the bottom of the file offers keywords too.
        request(3, "textDocument/completion", at(4, 0)),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let labels = |id: i64| -> Vec<String> {
        response(&replies, id)
            .get("items")
            .and_then(Json::arr)
            .expect("items")
            .iter()
            .map(|item| item.get("label").and_then(Json::str).unwrap().to_string())
            .collect()
    };
    let from_the_file = labels(2);
    assert!(
        from_the_file.contains(&"hils".to_string()),
        "{from_the_file:?}"
    );
    assert!(!from_the_file.iter().any(|label| label == "let"));
    let all = labels(3);
    assert!(all.contains(&"return".to_string()), "{all:?}");
    assert!(all.contains(&"hils".to_string()), "{all:?}");
}

#[test]
fn definition_finds_the_declaration() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(PROGRAM),
        // Inside the call to `hils`.
        request(2, "textDocument/definition", at(5, 6)),
        // Inside the use of the parameter `navn` in the interpolation.
        request(3, "textDocument/definition", at(1, 13)),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let start = |id: i64| -> (i64, i64) {
        let range = response(&replies, id).get("range").expect("a range");
        let start = range.get("start").expect("a start");
        (
            start.get("line").and_then(Json::int).unwrap(),
            start.get("character").and_then(Json::int).unwrap(),
        )
    };
    assert_eq!(start(2), (0, 3));
    assert_eq!(
        response(&replies, 2).get("uri").and_then(Json::str),
        Some(URI)
    );
    assert_eq!(start(3), (0, 8));
}

#[test]
fn diagnostics_follow_the_text_and_count_utf16() {
    let emoji = "fn main() { let x = \"😀\"; skriv(x) }";
    let accented = "fn main() { let blåbær = 1; skriv(blåbær) }";
    let fixed = "fn main() { let x = \"😀\"; print(x) }";
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(emoji),
        change(fixed, 2),
        change(accented, 3),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let notifications: Vec<&Json> = replies
        .iter()
        .filter(|message| {
            message.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics")
        })
        .collect();
    assert_eq!(notifications.len(), 3, "one publish per change");
    let diagnostics = |index: usize| -> Vec<&Json> {
        notifications[index]
            .get("params")
            .and_then(|params| params.get("diagnostics"))
            .and_then(Json::arr)
            .expect("diagnostics")
            .iter()
            .collect()
    };
    let first = diagnostics(0);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].get("code").and_then(Json::str), Some("E1042"));
    assert_eq!(
        first[0]
            .get("range")
            .and_then(|range| range.get("start"))
            .and_then(|start| start.get("character"))
            .and_then(Json::int),
        // `fn main() { let x = "😀"; ` is 26 UTF-16 units.
        Some(26)
    );
    assert!(diagnostics(1).is_empty(), "the fixed text has no errors");
    let third = diagnostics(2);
    assert_eq!(third.len(), 1);
    assert_eq!(third[0].get("code").and_then(Json::str), Some("E1042"));
    assert_eq!(
        third[0]
            .get("range")
            .and_then(|range| range.get("start"))
            .and_then(|start| start.get("character"))
            .and_then(Json::int),
        // `fn main() { let blåbær = 1; ` is 28 UTF-16 units.
        Some(28)
    );
}

fn rename_at(line: i64, character: i64, new_name: &str) -> Json {
    let Json::Obj(mut fields) = at(line, character) else {
        unreachable!("at builds an object")
    };
    fields.push(("newName".into(), Json::from(new_name)));
    Json::Obj(fields)
}

#[test]
fn hover_explains_a_function() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(PROGRAM),
        request(2, "textDocument/hover", at(0, 4)),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let value = response(&replies, 2)
        .get("contents")
        .and_then(|contents| contents.get("value"))
        .and_then(Json::str)
        .expect("hover markdown");
    assert!(value.contains("fn hils(navn: String) -> String"), "{value}");
    let start = response(&replies, 2)
        .get("range")
        .and_then(|range| range.get("start"))
        .and_then(|start| start.get("line"))
        .and_then(Json::int);
    assert_eq!(start, Some(0));
}

#[test]
fn rename_rewrites_every_use() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(PROGRAM),
        request(2, "textDocument/rename", rename_at(0, 4, "hei")),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let edits = response(&replies, 2)
        .get("changes")
        .and_then(|changes| changes.get(URI))
        .and_then(Json::arr)
        .expect("edits for the open document");
    // The declaration and the call, not the parameter or the string.
    assert_eq!(edits.len(), 2, "{edits:?}");
    for edit in edits {
        assert_eq!(
            edit.get("newText").and_then(Json::str),
            Some("hei"),
            "{edit:?}"
        );
    }
}

#[test]
fn rename_refuses_an_ambiguous_name() {
    let two = "fn a() {\n    let x = 1\n}\n\nfn b() {\n    let x = 2\n}\n";
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(two),
        request(2, "textDocument/rename", rename_at(1, 9, "y")),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let error = replies
        .iter()
        .find(|message| message.get("id").and_then(Json::int) == Some(2))
        .and_then(|message| message.get("error"))
        .expect("an error, not a half rename");
    assert!(
        error
            .get("message")
            .and_then(Json::str)
            .unwrap_or_default()
            .contains("another declaration"),
        "{error:?}"
    );
}

#[test]
fn member_completion_uses_the_declared_type() {
    let src = "struct Punkt {\n    var x: Int\n    var y: Int\n}\n\nfn main() {\n    let p: Punkt = Punkt(x: 1, y: 2)\n    p.\n}\n";
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(src),
        request(2, "textDocument/completion", at(7, 6)),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let labels: Vec<String> = response(&replies, 2)
        .get("items")
        .and_then(Json::arr)
        .expect("items")
        .iter()
        .map(|item| item.get("label").and_then(Json::str).unwrap().to_string())
        .collect();
    assert!(labels.contains(&"x".to_string()), "{labels:?}");
    assert!(labels.contains(&"y".to_string()), "{labels:?}");
    // After a `.` only the members, not keywords or unrelated names.
    assert!(!labels.contains(&"return".to_string()), "{labels:?}");
    assert!(!labels.contains(&"Punkt".to_string()), "{labels:?}");
}

fn doc_params() -> Json {
    Json::Obj(vec![(
        "textDocument".into(),
        Json::Obj(vec![("uri".into(), Json::from(URI))]),
    )])
}

const SYMBOLS: &str = "struct Punkt {\n    var x: Int\n    fn lengde() -> Int { x }\n}\n\nenum Farge { rød, grønn }\n\nconst MAKS = 3\n\nfn ærlig() {}\n\ntjeneste Lager {\n    melding hent() -> Int { 1 }\n}\n\napp Vindu {\n    vis { Tekst(\"x\") }\n}\n";

fn symbol_names(symbols: &[Json]) -> Vec<(String, i64)> {
    symbols
        .iter()
        .map(|s| {
            (
                s.get("name").and_then(Json::str).unwrap().to_string(),
                s.get("kind").and_then(Json::int).unwrap(),
            )
        })
        .collect()
}

#[test]
fn document_symbols_form_a_tree_of_every_declaration_kind() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(SYMBOLS),
        request(2, "textDocument/documentSymbol", doc_params()),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let init = response(&replies, 1)
        .get("capabilities")
        .and_then(|c| c.get("documentSymbolProvider"));
    assert_eq!(init.and_then(Json::as_bool), Some(true));
    let top = response(&replies, 2).arr().expect("an array of symbols");
    assert_eq!(
        symbol_names(top),
        vec![
            ("Punkt".to_string(), 23),
            ("Farge".to_string(), 10),
            ("MAKS".to_string(), 14),
            ("ærlig".to_string(), 12),
            ("Lager".to_string(), 5),
            ("Vindu".to_string(), 5),
        ]
    );
    let children = |i: usize| {
        symbol_names(
            top[i]
                .get("children")
                .and_then(Json::arr)
                .unwrap_or_default(),
        )
    };
    assert_eq!(
        children(0),
        vec![("x".to_string(), 8), ("lengde".to_string(), 6)]
    );
    assert_eq!(
        children(1),
        vec![("rød".to_string(), 22), ("grønn".to_string(), 22)]
    );
    assert_eq!(children(4), vec![("hent".to_string(), 6)]);
    // The selection range of `ærlig` counts UTF-16 units: `fn ` is three.
    let sel = top[3].get("selectionRange").expect("selectionRange");
    let start = sel.get("start").unwrap();
    assert_eq!(start.get("line").and_then(Json::int), Some(9));
    assert_eq!(start.get("character").and_then(Json::int), Some(3));
    let end = sel.get("end").unwrap();
    assert_eq!(end.get("character").and_then(Json::int), Some(8));
    // The full range of the struct covers its whole body.
    let range = top[0].get("range").unwrap();
    assert_eq!(
        range
            .get("end")
            .and_then(|e| e.get("line"))
            .and_then(Json::int),
        Some(3)
    );
}

#[test]
fn workspace_symbols_search_open_files_by_substring() {
    let query = |q: &str| Json::Obj(vec![("query".into(), Json::from(q))]);
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(SYMBOLS),
        request(2, "workspace/symbol", query("er")),
        request(3, "workspace/symbol", query("")),
        request(4, "workspace/symbol", query("zzz")),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let found = |id: i64| {
        response(&replies, id)
            .arr()
            .expect("an array")
            .iter()
            .map(|s| s.get("name").and_then(Json::str).unwrap().to_string())
            .collect::<Vec<_>>()
    };
    // A case-insensitive substring: only `Lager` contains "er".
    assert_eq!(found(2), vec!["Lager".to_string()]);
    assert!(found(3).contains(&"ærlig".to_string()));
    assert!(found(3).contains(&"lengde".to_string()));
    assert!(found(4).is_empty());
    let hit = |q: &str| {
        let mut m = vec![
            request(
                1,
                "initialize",
                Json::Obj(vec![("processId".into(), Json::Null)]),
            ),
            open(SYMBOLS),
            request(2, "workspace/symbol", query(q)),
        ];
        m.extend(shutdown());
        let r = run(m);
        let first = response(&r, 2).arr().unwrap()[0].clone();
        (
            first.get("name").and_then(Json::str).unwrap().to_string(),
            first
                .get("location")
                .and_then(|l| l.get("uri"))
                .and_then(Json::str)
                .unwrap()
                .to_string(),
        )
    };
    assert_eq!(hit("LAG"), ("Lager".to_string(), URI.to_string()));
}

const SHADOW: &str = "fn f(x: Int) -> Int {\n    let y = x + 1\n    return y\n}\n\nfn g() -> Int {\n    let x = 5\n    return x\n}\n";

fn references_at(line: i64, character: i64, include_declaration: bool) -> Json {
    let mut params = at(line, character);
    if let Json::Obj(fields) = &mut params {
        fields.push((
            "context".into(),
            Json::Obj(vec![(
                "includeDeclaration".into(),
                Json::Bool(include_declaration),
            )]),
        ));
    }
    params
}

fn start_lines(result: &Json) -> Vec<i64> {
    result
        .arr()
        .expect("an array")
        .iter()
        .map(|l| {
            let range = l.get("range").unwrap();
            range
                .get("start")
                .and_then(|s| s.get("line"))
                .and_then(Json::int)
                .unwrap()
        })
        .collect()
}

#[test]
fn references_and_highlights_follow_the_declaration_not_the_name() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(SHADOW),
        // `x` the parameter of `f`, from its declaration and from a use.
        request(2, "textDocument/references", references_at(0, 5, true)),
        request(3, "textDocument/references", references_at(1, 12, true)),
        request(4, "textDocument/references", references_at(0, 5, false)),
        // `x` the local of `g`.
        request(5, "textDocument/references", references_at(7, 11, true)),
        request(6, "textDocument/documentHighlight", at(1, 12)),
        // Nothing to find on a keyword or a literal.
        request(7, "textDocument/references", references_at(1, 4, true)),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    assert_eq!(
        response(&replies, 1)
            .get("capabilities")
            .and_then(|c| c.get("referencesProvider"))
            .and_then(Json::as_bool),
        Some(true)
    );
    assert_eq!(start_lines(response(&replies, 2)), vec![0, 1]);
    assert_eq!(start_lines(response(&replies, 3)), vec![0, 1]);
    assert_eq!(start_lines(response(&replies, 4)), vec![1]);
    assert_eq!(start_lines(response(&replies, 5)), vec![6, 7]);
    assert_eq!(start_lines(response(&replies, 6)), vec![0, 1]);
    let uri = response(&replies, 2).arr().unwrap()[0]
        .get("uri")
        .and_then(Json::str);
    assert_eq!(uri, Some(URI));
    assert!(response(&replies, 7).arr().unwrap().is_empty());
}

#[test]
fn references_are_exactly_the_places_rename_edits() {
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(PROGRAM),
        request(2, "textDocument/references", references_at(0, 4, true)),
        request(3, "textDocument/rename", rename_at(0, 4, "ny")),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let ranges = |items: &[Json], key: &str| -> Vec<String> {
        items
            .iter()
            .map(|i| {
                let range = if key.is_empty() {
                    i.get("range").unwrap()
                } else {
                    i.get(key).unwrap()
                };
                range.write()
            })
            .collect()
    };
    let refs = ranges(response(&replies, 2).arr().unwrap(), "range");
    let edits = response(&replies, 3)
        .get("changes")
        .and_then(|c| c.get(URI))
        .and_then(Json::arr)
        .unwrap();
    let renamed = ranges(edits, "range");
    assert_eq!(refs.len(), 2);
    assert_eq!(refs, renamed);
}

#[test]
fn formatting_returns_what_varde_fmt_writes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["examples", "tests/run"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        names.sort();
        files.extend(names);
    }
    assert!(files.len() >= 80, "only {} files", files.len());
    let mut messages = vec![request(
        1,
        "initialize",
        Json::Obj(vec![("processId".into(), Json::Null)]),
    )];
    let mut texts = Vec::new();
    for (i, path) in files.iter().enumerate() {
        let text = std::fs::read_to_string(path).unwrap();
        messages.push(if i == 0 {
            open(&text)
        } else {
            change(&text, i as i64 + 1)
        });
        messages.push(request(
            100 + i as i64,
            "textDocument/formatting",
            doc_params(),
        ));
        texts.push(text);
    }
    // A file with a syntax error gets no edit, not a damaged file.
    let broken = "fn main( {\n";
    messages.push(change(broken, 1000));
    messages.push(request(2000, "textDocument/formatting", doc_params()));
    // A file that is not formatted gets one edit over the whole text.
    let messy = "fn   main( ) {   print( \"x\" )  }\n";
    messages.push(change(messy, 1001));
    messages.push(request(2001, "textDocument/formatting", doc_params()));
    messages.extend(shutdown());
    let replies = run(messages);
    assert_eq!(
        response(&replies, 1)
            .get("capabilities")
            .and_then(|c| c.get("documentFormattingProvider"))
            .and_then(Json::as_bool),
        Some(true)
    );
    for (i, text) in texts.iter().enumerate() {
        let edits = response(&replies, 100 + i as i64).arr().expect("edits");
        let expected = varde_syntax::fmt::format(text, varde_syntax::fmt::Keywords::Keep)
            .expect("the corpus formats");
        if expected == *text {
            assert!(edits.is_empty(), "{}: needless edit", files[i].display());
        } else {
            assert_eq!(edits.len(), 1, "{}", files[i].display());
            assert_eq!(
                edits[0].get("newText").and_then(Json::str),
                Some(expected.as_str()),
                "{}",
                files[i].display()
            );
        }
    }
    assert!(response(&replies, 2000).arr().unwrap().is_empty());
    let edits = response(&replies, 2001).arr().unwrap();
    assert_eq!(edits.len(), 1);
    let want = varde_syntax::fmt::format(messy, varde_syntax::fmt::Keywords::Keep).unwrap();
    assert_eq!(
        edits[0].get("newText").and_then(Json::str),
        Some(want.as_str())
    );
    let end = edits[0].get("range").and_then(|r| r.get("end")).unwrap();
    assert_eq!(end.get("line").and_then(Json::int), Some(1));
    assert_eq!(end.get("character").and_then(Json::int), Some(0));
}

const CALLS: &str = "fn hils(navn: String, alder: Int) -> String {\n    \"x\"\n}\n\nfn main() {\n    hils(\"a\", 3)\n    hils(alder: 3, navn: \"b\")\n    print(\"ø\")\n}\n";

#[test]
fn signature_help_names_the_active_parameter() {
    let sig = |id: i64, line: i64, character: i64| {
        request(id, "textDocument/signatureHelp", at(line, character))
    };
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(CALLS),
        sig(2, 5, 9),  // after `hils(`
        sig(3, 5, 14), // after `"a", `
        sig(4, 6, 25), // after `hils(alder: 3, navn: ` -> labelled `navn`
        sig(5, 6, 16), // after `hils(alder: ` -> labelled `alder`
        sig(6, 4, 4),  // not in a call
        sig(7, 7, 11), // `print(` is not declared in the file
        sig(8, 6, 19), // after `hils(alder: 3, ` -> the second argument
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let provider = response(&replies, 1)
        .get("capabilities")
        .and_then(|c| c.get("signatureHelpProvider"))
        .expect("signatureHelpProvider");
    assert!(provider.get("triggerCharacters").is_some());
    let active = |id: i64| {
        response(&replies, id)
            .get("activeParameter")
            .and_then(Json::int)
    };
    assert_eq!(active(2), Some(0));
    assert_eq!(active(3), Some(1));
    assert_eq!(active(4), Some(0));
    assert_eq!(active(5), Some(1));
    assert_eq!(active(8), Some(1));
    let first = response(&replies, 2)
        .get("signatures")
        .and_then(Json::arr)
        .unwrap();
    assert_eq!(
        first[0].get("label").and_then(Json::str),
        Some("fn hils(navn: String, alder: Int) -> String")
    );
    let labels: Vec<_> = first[0]
        .get("parameters")
        .and_then(Json::arr)
        .unwrap()
        .iter()
        .map(|p| p.get("label").and_then(Json::str).unwrap())
        .collect();
    assert_eq!(labels, vec!["navn: String", "alder: Int"]);
    assert_eq!(response(&replies, 6), &Json::Null);
    assert_eq!(response(&replies, 7), &Json::Null);
}

const TOKENS: &str = "fn hils(navn: String) -> String {\n    \"Hei, \\(navn) æ\"\n}\n// ærlig kommentar\nconst N = 42\n";

fn decode(data: &[Json]) -> Vec<(i64, i64, i64, i64)> {
    let ints: Vec<i64> = data.iter().map(|d| d.int().unwrap()).collect();
    assert_eq!(ints.len() % 5, 0);
    let (mut line, mut start) = (0, 0);
    ints.chunks(5)
        .map(|c| {
            line += c[0];
            start = if c[0] == 0 { start + c[1] } else { c[1] };
            (line, start, c[2], c[3])
        })
        .collect()
}

#[test]
fn semantic_tokens_cover_the_lexer_tokens_without_overlap() {
    let tokens = |id: i64| request(id, "textDocument/semanticTokens/full", doc_params());
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(TOKENS),
        tokens(2),
    ];
    // Every example and test program: sorted, no overlap, and one number
    // token per number literal.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["examples", "tests/run"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        names.sort();
        files.extend(names);
    }
    let mut texts = Vec::new();
    for (i, path) in files.iter().enumerate() {
        let text = std::fs::read_to_string(path).unwrap();
        messages.push(change(&text, i as i64 + 2));
        messages.push(tokens(100 + i as i64));
        texts.push(text);
    }
    messages.extend(shutdown());
    let replies = run(messages);
    let legend = response(&replies, 1)
        .get("capabilities")
        .and_then(|c| c.get("semanticTokensProvider"))
        .and_then(|p| p.get("legend"))
        .and_then(|l| l.get("tokenTypes"))
        .and_then(Json::arr)
        .expect("a legend")
        .iter()
        .map(|t| t.str().unwrap().to_string())
        .collect::<Vec<_>>();
    let name = |t: i64| legend[t as usize].as_str();
    let data = response(&replies, 2)
        .get("data")
        .and_then(Json::arr)
        .expect("data");
    let list = decode(data);
    let has = |line: i64, start: i64, len: i64, kind: &str| {
        list.iter()
            .any(|&(l, s, n, t)| (l, s, n) == (line, start, len) && name(t) == kind)
    };
    assert!(has(0, 0, 2, "keyword"), "{list:?}");
    assert!(has(0, 3, 4, "function"), "{list:?}");
    assert!(has(0, 8, 4, "variable"), "{list:?}");
    assert!(has(0, 14, 6, "type"), "{list:?}");
    assert!(has(1, 4, 16, "string"), "{list:?}"); // `"Hei, \(navn) æ"`: 16 UTF-16 units
    assert!(has(3, 0, 18, "comment"), "{list:?}"); // `// ærlig kommentar`
    assert!(has(4, 6, 1, "type"), "{list:?}"); // N (uppercase) is a name of a constant: type-like
    assert!(has(4, 10, 2, "number"), "{list:?}");
    for (i, text) in texts.iter().enumerate() {
        let data = response(&replies, 100 + i as i64)
            .get("data")
            .and_then(Json::arr)
            .expect("data");
        let list = decode(data);
        let mut last = (-1, -1, 0);
        for &(line, start, len, _) in &list {
            assert!(len > 0);
            assert!(
                (line, start) >= (last.0, last.1 + last.2),
                "{}: overlap at {line}:{start}",
                files[i].display()
            );
            last = (line, start, len);
        }
        let numbers = list.iter().filter(|t| name(t.3) == "number").count();
        let (lexed, _) = varde_syntax::lex_all(text);
        let expected = lexed
            .tokens
            .iter()
            .filter(|t| {
                matches!(
                    t.kind,
                    varde_syntax::TokenKind::Int(_) | varde_syntax::TokenKind::Float(_)
                )
            })
            .count();
        assert_eq!(numbers, expected, "{}", files[i].display());
    }
}

#[test]
fn comptime_errors_are_published_as_diagnostics() {
    let src = "fn dele(a: Int, b: Int) -> Int { a / b }\nfn main() {\n    print(\"\\(comptime dele(1, 0))\")\n}\n";
    let mut messages = vec![
        request(
            1,
            "initialize",
            Json::Obj(vec![("processId".into(), Json::Null)]),
        ),
        open(src),
    ];
    messages.extend(shutdown());
    let replies = run(messages);
    let published = replies
        .iter()
        .find(|m| m.get("method").and_then(Json::str) == Some("textDocument/publishDiagnostics"))
        .expect("diagnostics");
    let list = published
        .get("params")
        .and_then(|p| p.get("diagnostics"))
        .and_then(Json::arr)
        .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].get("code").and_then(Json::str), Some("E0310"));
    let start = list[0].get("range").and_then(|r| r.get("start")).unwrap();
    assert_eq!(start.get("line").and_then(Json::int), Some(2));
    assert_eq!(start.get("character").and_then(Json::int), Some(13));
}
