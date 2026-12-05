// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Table-driven type checker tests: every file in `tests/check/ok` must
//! check without errors; every file in `tests/check/err` must give the
//! error named in its header. Header lines as in `tests/parse`:
//!
//! ```text
//! // rule: <topics this case covers>
//! // error: <expected first error message>       (err only)
//! // at: <line>:<column>, counted from the first line after the header
//! ```

use std::path::Path;
use varde_syntax::line_col;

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
        .join("../../tests/check")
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
            for line in src.lines() {
                let Some((key, value)) = line.strip_prefix("// ").and_then(|l| l.split_once(": "))
                else {
                    break;
                };
                match key {
                    "SPDX-License-Identifier" => {}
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

#[test]
fn at_least_200_cases_pass() {
    let (ok, err) = (cases("ok"), cases("err"));
    let mut failures = Vec::new();
    for case in &ok {
        if let Err(errors) = varde_cli::check(&case.src) {
            failures.push(format!(
                "{}: {}",
                case.name,
                errors[0].render("", &case.src)
            ));
        }
    }
    for case in &err {
        let expected = case
            .error
            .as_deref()
            .unwrap_or_else(|| panic!("{}: no '// error:'", case.name));
        let errors = match varde_cli::check(&case.src) {
            Ok(_) => {
                failures.push(format!("{}: checked without errors", case.name));
                continue;
            }
            Err(e) => e,
        };
        let first = &errors[0];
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
        if !varde_syntax::messages::lookup(&first.message).complete {
            failures.push(format!(
                "{}: {:?} is not in the catalogue",
                case.name, first.message
            ));
        }
    }
    for case in ok.iter().chain(&err) {
        if case.rules.is_empty() {
            failures.push(format!("{}: no '// rule:' line", case.name));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let total = ok.len() + err.len();
    println!(
        "check cases: {} ok, {} err, {total} total",
        ok.len(),
        err.len()
    );
    assert!(total >= 200, "only {total} cases");
    assert!(err.len() >= 100, "only {} invalid programs", err.len());
}
