// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V1 acceptance tests: the examples and the specification agree with the
//! parser.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn examples() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = std::fs::read_dir(root().join("examples"))
        .expect("examples/ exists")
        .map(|e| e.expect("readable entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .map(|p| {
            let name = p.file_name().expect("name").to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&p).expect("readable example"))
        })
        .collect();
    found.sort();
    found
}

#[test]
fn all_examples_parse() {
    let examples = examples();
    assert!(examples.len() >= 20, "only {} examples", examples.len());
    let errors: Vec<String> = examples
        .iter()
        .filter_map(|(name, src)| varde_syntax::parse(src).err().map(|d| d.render(name, src)))
        .collect();
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    // Every example must contain real declarations, not just comments.
    for (name, src) in &examples {
        let file = varde_syntax::parse(src).expect("parsed above");
        assert!(!file.items.is_empty(), "{name} is empty");
    }
}

/// The code block under "Mål for syntaksen" in AGENTS.md, without its
/// four-space indentation.
fn agents_example() -> String {
    let agents = std::fs::read_to_string(root().join("AGENTS.md")).expect("AGENTS.md exists");
    let block: Vec<&str> = agents
        .lines()
        .skip_while(|l| !l.starts_with("Mål for syntaksen"))
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .map(|l| &l[4..])
        .collect();
    assert_eq!(block.first(), Some(&"app Teller {"));
    block.join("\n") + "\n"
}

#[test]
fn teller_is_the_agents_example() {
    let teller = std::fs::read_to_string(root().join("examples/01_teller.varde")).unwrap();
    // The licence line comes first; everything after it is the example
    // from AGENTS.md character for character.
    let code = teller
        .strip_prefix("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n")
        .expect("01_teller.varde starts with its SPDX line");
    assert_eq!(code, agents_example());
    let file = varde_syntax::parse(&teller).unwrap();
    let varde_syntax::ItemKind::App(app) = &file.items[0].kind else {
        panic!("not an app")
    };
    assert_eq!(app.name.name, "Teller");
    assert_eq!(app.members.len(), 2);
}

#[test]
fn spec_snippets_parse() {
    let spec = std::fs::read_to_string(root().join("docs/spec.md")).unwrap();
    let mut snippets = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (index, line) in spec.lines().enumerate() {
        match &mut current {
            None if line == "```varde" => current = Some((index + 2, String::new())),
            None => {}
            Some(_) if line == "```" => snippets.extend(current.take()),
            Some((_, text)) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    assert!(current.is_none(), "unclosed code block in spec");
    assert!(snippets.len() >= 10, "only {} snippets", snippets.len());
    for (line, src) in snippets {
        if let Err(d) = varde_syntax::parse(&src) {
            panic!(
                "docs/spec.md, block starting at line {line}: {}",
                d.render("snippet", &src)
            );
        }
        // Each block is a whole program: it also has to pass the checker.
        if let Err(e) = varde_cli::check(&src) {
            panic!(
                "docs/spec.md, block starting at line {line} does not type-check:\n{}",
                e.iter()
                    .map(|d| d.render("snippet", &src))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
    }
}

#[test]
fn guide_snippets_type_check() {
    // Every `varde` block in both guides is a whole program that checks.
    for guide in ["docs/guide-en.md", "docs/guide-no.md"] {
        let text = std::fs::read_to_string(root().join(guide)).unwrap();
        let mut count = 0;
        let mut current: Option<(usize, String)> = None;
        let mut blocks = Vec::new();
        for (index, line) in text.lines().enumerate() {
            match &mut current {
                None if line == "```varde" => current = Some((index + 2, String::new())),
                None => {}
                Some(_) if line == "```" => blocks.extend(current.take()),
                Some((_, body)) => {
                    body.push_str(line);
                    body.push('\n');
                }
            }
        }
        assert!(current.is_none(), "unclosed code block in {guide}");
        for (line, src) in blocks {
            count += 1;
            if let Err(e) = varde_cli::check(&src) {
                panic!(
                    "{guide}, block starting at line {line} does not type-check:\n{}",
                    e.iter()
                        .map(|d| d.render("snippet", &src))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
        }
        assert!(count >= 8, "{guide}: only {count} blocks");
    }
}

#[test]
fn compilable_examples_run() {
    // Examples inside the subset the back end supports must really run.
    let src = std::fs::read_to_string(root().join("examples/02_hei.varde")).unwrap();
    let wasm = varde_cli::compile(&src).unwrap();
    assert_eq!(varde_host_mock::run(&wasm).unwrap().log, "Hei, verden!\n");
}

/// Examples that cannot be type-checked yet, with the reason; each is in
/// docs/STUBS.md.
const NOT_YET: &[(&str, &str)] = &[(
    "18_moduler.varde",
    "imports a module from another package (V8)",
)];

#[test]
fn all_examples_type_check() {
    let mut failures = Vec::new();
    for (name, src) in examples() {
        let expected_to_fail = NOT_YET.iter().any(|(n, _)| *n == name);
        match (varde_cli::check(&src), expected_to_fail) {
            (Ok(_), false) | (Err(_), true) => {}
            (Ok(_), true) => failures.push(format!("{name} checks now; remove it from NOT_YET")),
            (Err(e), false) => failures.push(
                e.iter()
                    .map(|d| d.render(&name, &src))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// V4: every example with `main` runs and prints what its `.expected`
/// file says (written by hand from the source), without leaks.
#[test]
fn all_main_examples_run() {
    let mut ran = 0;
    let mut failures = Vec::new();
    for (name, src) in examples() {
        let path = root()
            .join("examples")
            .join(&name)
            .with_extension("expected");
        let Ok(expected) = std::fs::read_to_string(&path) else {
            continue;
        };
        ran += 1;
        let result = varde_cli::compile(&src)
            .map_err(|e| format!("{e:?}"))
            .and_then(|w| varde_host_mock::run(&w));
        match result {
            Ok(o) if o.log == expected && o.live == Some(0) => {}
            Ok(o) => failures.push(format!(
                "{name}: live {:?}\n{:?}\nexpected\n{expected:?}",
                o.live, o.log
            )),
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    assert_eq!(ran, 15, "expected 15 examples with main");
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
