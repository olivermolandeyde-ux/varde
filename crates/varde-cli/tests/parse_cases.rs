// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Table-driven parser tests: every file in `tests/parse/ok` must parse
//! without errors and format; every file in `tests/parse/err` must give the
//! error named in its header. Header lines:
//!
//! ```text
//! // rule: <grammar rules from docs/spec.md §3 this case covers>
//! // error: <expected first error message>       (err only)
//! // at: <line>:<column>, counted from the first line after the header
//! ```

use std::collections::BTreeSet;
use std::path::Path;
use varde_syntax::{line_col, parse_all};

struct Case {
    name: String,
    src: String,
    rules: Vec<String>,
    error: Option<String>,
    at: Option<(usize, usize)>,
    header_lines: usize,
}

fn cases(kind: &str) -> Vec<Case> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/parse")
        .join(kind);
    let mut found: Vec<Case> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .map(|path| {
            let src = std::fs::read_to_string(&path).unwrap();
            let name = format!("{kind}/{}", path.file_name().unwrap().to_string_lossy());
            let mut case = Case {
                name,
                src: src.clone(),
                rules: vec![],
                error: None,
                at: None,
                header_lines: 0,
            };
            for line in src.trim_start_matches('\u{feff}').lines() {
                let (key, value) = match line.strip_prefix("// ").and_then(|l| l.split_once(": ")) {
                    Some(kv) => kv,
                    None => break,
                };
                match key {
                    "SPDX-License-Identifier" => {}
                    // The partial-tree rule the file shows (plan v10.3 §8.5),
                    // checked by `partial_rules_are_covered`.
                    "partial" => {}
                    "rule" => case.rules.extend(value.split(", ").map(str::to_string)),
                    "error" => case.error = Some(value.to_string()),
                    "at" => {
                        let (l, c) = value.split_once(':').expect("at: line:col");
                        case.at = Some((l.parse().unwrap(), c.parse().unwrap()));
                    }
                    _ => break,
                }
                case.header_lines += 1;
            }
            case
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Names of the productions in the EBNF of docs/spec.md §3.
fn grammar_rules() -> BTreeSet<String> {
    let spec =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec.md"))
            .unwrap();
    let start = spec.find("## 3. Grammar").unwrap();
    let end = spec.find("## 4. Types").unwrap();
    spec[start..end]
        .lines()
        .filter_map(|l| l.strip_prefix("    "))
        .filter_map(|l| l.split_once(" =").map(|(name, _)| name.trim()))
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
        .map(str::to_string)
        .collect()
}

#[test]
fn at_least_150_cases_pass() {
    let (ok, err) = (cases("ok"), cases("err"));
    let mut failures = Vec::new();
    for case in &ok {
        let (_, errors) = parse_all(&case.src);
        if let Some(d) = errors.first() {
            failures.push(format!("{}: {}", case.name, d.render("", &case.src)));
        } else if let Err(e) =
            varde_syntax::fmt::format(&case.src, varde_syntax::fmt::Keywords::Keep)
        {
            failures.push(format!("{}: fmt failed: {:?}", case.name, e[0].message));
        }
    }
    for case in &err {
        let expected = case
            .error
            .as_deref()
            .unwrap_or_else(|| panic!("{}: no '// error:' line", case.name));
        let (_, errors) = parse_all(&case.src);
        let Some(first) = errors.first() else {
            failures.push(format!("{}: parsed without errors", case.name));
            continue;
        };
        if first.message != expected {
            failures.push(format!(
                "{}: expected {expected:?}\n    got {:?}",
                case.name, first.message
            ));
            continue;
        }
        if let Some(at) = case.at {
            let (line, col) = line_col(&case.src, first.span.start);
            let got = (line - case.header_lines, col);
            if got != at {
                failures.push(format!(
                    "{}: expected at {}:{}, got {}:{}",
                    case.name, at.0, at.1, got.0, got.1
                ));
            }
        }
        assert!(
            varde_syntax::messages::lookup(&first.message).complete,
            "{}",
            case.name
        );
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let total = ok.len() + err.len();
    println!(
        "parse cases: {} ok, {} err, {total} total",
        ok.len(),
        err.len()
    );
    assert!(total >= 150, "only {total} cases");
    assert!(err.len() >= 50, "only {} error cases", err.len());
}

#[test]
fn every_grammar_rule_has_a_case() {
    let rules = grammar_rules();
    assert!(
        rules.len() >= 50,
        "found only {} rules in the spec",
        rules.len()
    );
    let mut covered = BTreeSet::new();
    for case in cases("ok").iter().chain(&cases("err")) {
        for rule in &case.rules {
            assert!(
                rules.contains(rule),
                "{}: '{rule}' is not a rule in docs/spec.md §3",
                case.name
            );
            covered.insert(rule.clone());
        }
    }
    let missing: Vec<&String> = rules.difference(&covered).collect();
    assert!(missing.is_empty(), "rules without a case: {missing:?}");
    // Every rule should also be shown working, not only failing.
    let ok_rules: BTreeSet<String> = cases("ok").into_iter().flat_map(|c| c.rules).collect();
    let only_err: Vec<&String> = rules.difference(&ok_rules).collect();
    assert!(
        only_err.is_empty(),
        "rules with no passing case: {only_err:?}"
    );
}
