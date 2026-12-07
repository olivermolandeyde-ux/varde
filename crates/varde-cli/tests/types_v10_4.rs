// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.4.1: the Rust side of the type-checker contract (plan v10.4 §4 and
//! §7): the canonical dump of the Rust checker (`support/type_dump.rs`),
//! the comparator (`support/type_compare.rs`) and the facts the Varde
//! checker relies on (the oracle is deterministic, every checker message
//! has its own catalogue entry). The Varde side is in `types_varde.rs`.

#[allow(dead_code)] // each test binary uses a subset of the dumper.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // used through `type_compare`.
#[path = "support/compare.rs"]
mod compare;
#[allow(dead_code)] // each test binary uses a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/type_compare.rs"]
mod type_compare;
#[allow(dead_code)] // each test binary uses a subset of the type dumper.
#[path = "support/type_dump.rs"]
mod type_dump;

use std::collections::BTreeMap;

use type_compare::Class;

/// The sources the contract tests run on: the checker's own cases, the
/// examples, the run programs, the parser's valid files, the spec blocks
/// and the app template. Files with syntax errors are not checked.
fn sources() -> Vec<corpus::Source> {
    let mut found = corpus::check_cases();
    found.extend(
        corpus::base()
            .into_iter()
            .filter(|s| s.group != "tests/parse/err" && s.group != "synthetic"),
    );
    found.extend(
        corpus::extra()
            .into_iter()
            .filter(|s| s.group == "spec" || s.group == "templates/app"),
    );
    found
}

/// `(name, dump)` for every source that parses.
fn dumps(with_std: bool) -> Vec<(String, String)> {
    corpus::big_stack(move || {
        sources()
            .into_iter()
            .filter_map(|s| type_dump::dump_check(&s.text, with_std).map(|d| (s.name, d)))
            .collect()
    })
}

/// The count in a section header such as `TYPES 12`.
fn count(dump: &str, header: &str) -> usize {
    dump.lines()
        .find_map(|l| l.strip_prefix(header)?.strip_prefix(' ')?.parse().ok())
        .unwrap_or_else(|| panic!("no {header} header"))
}

/// The dump is written for every file of the corpus, the headers match
/// the lines under them, the library has no errors, `tests/check/ok` has
/// none and every file in `tests/check/err` has at least one.
#[test]
fn type_dump_covers_the_corpus() {
    let all = dumps(false);
    let mut per_group: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut types, mut res, mut decls) = (0, 0, 0);
    for (name, dump) in &all {
        let group = if name.starts_with("tests/check/ok") {
            "check/ok"
        } else if name.starts_with("tests/check/err") {
            "check/err"
        } else {
            "other"
        };
        *per_group.entry(group).or_default() += 1;
        assert_eq!(count(dump, "STD_ERRORS"), 0, "{name}: library errors");
        let errors = count(dump, "ERRORS");
        match group {
            "check/ok" => assert_eq!(errors, 0, "{name}:\n{dump}"),
            "check/err" => assert!(errors > 0, "{name} has no error"),
            _ => {}
        }
        let lines: Vec<&str> = dump.lines().collect();
        let under = |header: &str, line: &dyn Fn(&str) -> bool| {
            let at = lines
                .iter()
                .position(|l| l.starts_with(&format!("{header} ")))
                .unwrap();
            lines[at + 1..]
                .iter()
                .take_while(|l| !l.chars().next().unwrap().is_ascii_uppercase() || line(l))
                .filter(|l| line(l))
                .count()
        };
        assert_eq!(
            under("ERRORS", &|l| l.starts_with("ERR ")),
            errors,
            "{name}"
        );
        let n = count(dump, "DECLS");
        assert_eq!(under("DECLS", &|l| l.starts_with("D ")), n, "{name}");
        decls += n;
        let n = count(dump, "TYPES");
        assert_eq!(under("TYPES", &|l| l.starts_with("T 1 ")), n, "{name}");
        types += n;
        let n = count(dump, "RES");
        assert_eq!(under("RES", &|l| l.starts_with("R 1 ")), n, "{name}");
        res += n;
    }
    println!(
        "{} files dumped {per_group:?}: {decls} declarations, {types} expression types, {res} resolutions",
        all.len()
    );
    assert!(per_group["check/ok"] >= 114 && per_group["check/err"] >= 206);
    // Floors at the V10.4.1 counts (9 255, 1 159, 1 068), so a dumper that
    // silently drops a table fails.
    assert!(types >= 9_255 && res >= 1_159 && decls >= 1_068);

    // With the library: the library's declarations, names and tables too.
    let hello = "fn main() {\n    print(\"hei\")\n}\n";
    let full = corpus::big_stack(move || type_dump::dump_check(hello, true).unwrap());
    let user = corpus::big_stack(move || type_dump::dump_check(hello, false).unwrap());
    // `main` is the last declaration, so its id is the library's count.
    let main_id: usize = user
        .lines()
        .find_map(|l| {
            l.strip_prefix("D #")?
                .split_once(" fn \"main\"")?
                .0
                .parse()
                .ok()
        })
        .expect("main");
    assert!(main_id > 100, "{main_id} library declarations");
    assert_eq!(count(&full, "DECLS"), main_id + 1);
    assert!(full.lines().any(|l| l.starts_with("K \"Task\" #")));
    assert!(full.lines().any(|l| l.starts_with("T 0 @")));
    assert!(full.lines().any(|l| l.starts_with("R 0 @")));
    assert_eq!(count(&user, "DECLS"), 1, "{user}");
    assert!(user.contains("D #") && user.contains(" fn \"main\" owner=- file=1 @"));
    println!(
        "hello world with the library: {} declarations, {} types, {} resolutions",
        count(&full, "DECLS"),
        count(&full, "TYPES"),
        count(&full, "RES")
    );
}

/// The Rust checker is the oracle, so it must give the same dump every
/// time: its hash maps must not decide anything the dump shows.
#[test]
fn rust_checker_dump_is_deterministic() {
    let first = dumps(false);
    let second = dumps(false);
    assert_eq!(first.len(), second.len());
    for ((name, a), (_, b)) in first.iter().zip(&second) {
        assert!(
            type_compare::compare(a, b).is_ok(),
            "{name} differs between runs"
        );
    }
    let hello = "fn main() {\n    let x = [1, 2].antall\n    print(\"\\(x)\")\n}\n";
    let a = corpus::big_stack(move || type_dump::dump_check(hello, true).unwrap());
    let b = corpus::big_stack(move || type_dump::dump_check(hello, true).unwrap());
    assert_eq!(a, b);
    println!("{} files, twice, equal", first.len());
}

/// Every checker message is read back as the code of its own template:
/// the first catalogue template it fits (Rust's `messages::lookup`) is the
/// one the arguments in the dump come from, and its code is not E0000.
#[test]
fn checker_messages_fit_their_catalogue_entry() {
    let codes = corpus::big_stack(|| {
        let mut codes: BTreeMap<String, usize> = BTreeMap::new();
        for s in sources() {
            let (file, errors) = varde_syntax::parse_all(&s.text);
            if !errors.is_empty() {
                continue;
            }
            let checked = varde_types::check_program(&file);
            for e in &checked.errors {
                let code = varde_syntax::messages::catalogue()
                    .find(|(_, en, _)| ast_dump::fit(en, &e.message).is_some())
                    .map(|(c, _, _)| c);
                assert_eq!(code, Some(e.code()), "{}: {}", s.name, e.message);
                assert_ne!(e.code(), "E0000", "{}: {}", s.name, e.message);
                *codes.entry(e.code().to_string()).or_default() += 1;
            }
        }
        codes
    });
    let outside: Vec<&String> = codes
        .keys()
        .filter(|c| !c.starts_with("E1") && c.as_str() != "E0126")
        .collect();
    println!(
        "{} codes seen, {} errors; codes outside E1000-E1131: {outside:?}",
        codes.len(),
        codes.values().sum::<usize>()
    );
    assert!(
        outside.is_empty(),
        "checker codes outside E1xxx: {outside:?}"
    );
}

// ---- comparator mutants (plan §4: the comparator is tested with
// mutations of real dumps)

fn is_header(l: &str) -> bool {
    ["ERRORS", "STD_ERRORS", "DECLS", "GLOBALS", "TYPES", "RES"]
        .iter()
        .any(|h| {
            l.strip_prefix(h)
                .and_then(|r| r.strip_prefix(' '))
                .is_some_and(|r| r.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// The lines with every header count recomputed from the lines under it.
fn with_headers(lines: &[String]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        if is_header(l) {
            let name = l.split(' ').next().unwrap();
            let end = (i + 1..lines.len())
                .find(|&j| is_header(&lines[j]))
                .unwrap_or(lines.len());
            let body = &lines[i + 1..end];
            let n = match name {
                "ERRORS" | "STD_ERRORS" => body.iter().filter(|l| l.starts_with("ERR ")).count(),
                "DECLS" => body.iter().filter(|l| l.starts_with("D ")).count(),
                _ => body.len(),
            };
            out.push_str(&format!("{name} {n}\n"));
        } else {
            out.push_str(l);
            out.push('\n');
        }
        i += 1;
    }
    out
}

/// Replaces the first `@s..e` after byte `from` with `@s+1..e`.
fn shift_span(line: &str, from: usize) -> Option<String> {
    let at = from + line[from..].find('@')?;
    let digits: String = line[at + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let s: usize = digits.parse().ok()?;
    Some(format!(
        "{}@{}{}",
        &line[..at],
        s + 1,
        &line[at + 1 + digits.len()..]
    ))
}

/// Appends `x` to the quoted value after `key` (`key="…"` or `key=["…"`).
fn change_quoted(line: &str, key: &str) -> Option<String> {
    let at = line.find(key)? + key.len();
    let open = at + line[at..].find('"')?;
    let mut i = open + 1;
    let bytes = line.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => break,
            _ => i += 1,
        }
    }
    Some(format!("{}x{}", &line[..i], &line[i..]))
}

/// The indices of the lines in section `name`.
fn section(lines: &[String], name: &str) -> std::ops::Range<usize> {
    let head = format!("{name} ");
    let at = lines
        .iter()
        .position(|l| l.starts_with(&head) && is_header(l))
        .unwrap();
    let end = (at + 1..lines.len())
        .find(|&j| is_header(&lines[j]))
        .unwrap_or(lines.len());
    at + 1..end
}

/// Every mutant `(class, text)` of one dump.
fn mutants(dump: &str) -> Vec<(Class, String)> {
    let lines: Vec<String> = dump.lines().map(str::to_string).collect();
    let errs: Vec<usize> = section(&lines, "ERRORS").collect();
    let mut out = Vec::new();
    let mut edit = |class: Class, f: &dyn Fn(&mut Vec<String>) -> bool| {
        let mut m = lines.clone();
        if f(&mut m) {
            out.push((class, with_headers(&m)));
        }
    };
    // The user's errors.
    edit(Class::MissingError, &|m| {
        errs.first().map(|&i| m.remove(i)).is_some()
    });
    edit(Class::ExtraError, &|m| {
        let l = match errs.first() {
            Some(&i) => m[i].clone(),
            None => "ERR E1000 1:1 @0..1 args=[\"Int\",\"String\"] sugg=- en=\"expected 'Int', found 'String'\" no=\"forventet 'Int', fant 'String'\"".into(),
        };
        m.insert(1, l);
        true
    });
    for a in 0..errs.len().min(6) {
        for b in a + 1..errs.len().min(6) {
            edit(Class::WrongOrder, &|m| {
                if m[errs[a]] == m[errs[b]] {
                    return false;
                }
                m.swap(errs[a], errs[b]);
                true
            });
        }
    }
    let first_err = |m: &mut Vec<String>, f: &dyn Fn(&str) -> Option<String>| match errs.first() {
        Some(&i) => match f(&m[i]) {
            Some(l) => {
                m[i] = l;
                true
            }
            None => false,
        },
        None => false,
    };
    edit(Class::WrongSpan, &|m| first_err(m, &|l| shift_span(l, 0)));
    edit(Class::WrongCode, &|m| {
        first_err(m, &|l| Some(l.replacen("ERR E", "ERR E9", 1)))
    });
    edit(
        Class::WrongArgument,
        &|m| match errs.iter().find(|&&i| m[i].contains("args=[\"")) {
            Some(&i) => {
                m[i] = change_quoted(&m[i], "args=[").expect("argument");
                true
            }
            None => false,
        },
    );
    edit(Class::WrongSuggestion, &|m| {
        first_err(m, &|l| {
            if l.contains(" sugg=- ") {
                Some(l.replacen(" sugg=- ", " sugg=@0..0\"x\" ", 1))
            } else {
                change_quoted(l, " sugg=")
            }
        })
    });
    edit(Class::WrongText, &|m| {
        first_err(m, &|l| change_quoted(l, " no="))
    });
    edit(Class::WrongText, &|m| {
        first_err(m, &|l| change_quoted(l, " en="))
    });
    // The library's errors.
    edit(Class::StdError, &|m| {
        let at = section(m, "STD_ERRORS").start;
        m.insert(at, "ERR E1000 1:1 @0..1 args=[\"Int\",\"String\"] sugg=- en=\"expected 'Int', found 'String'\" no=\"forventet 'Int', fant 'String'\"".into());
        true
    });
    // Declarations and names.
    let decls = section(&lines, "DECLS");
    let globals = section(&lines, "GLOBALS");
    edit(
        Class::WrongDecl,
        &|m| match decls.clone().find(|&i| m[i].starts_with("  member ")) {
            Some(i) => {
                m.remove(i);
                true
            }
            None => false,
        },
    );
    edit(
        Class::WrongDecl,
        &|m| match decls.clone().find(|&i| m[i].contains(" mut=")) {
            Some(i) => {
                m[i] = if m[i].contains(" mut=0") {
                    m[i].replacen(" mut=0", " mut=1", 1)
                } else {
                    m[i].replacen(" mut=1", " mut=0", 1)
                };
                true
            }
            None => false,
        },
    );
    edit(
        Class::WrongDecl,
        &|m| match decls.clone().find(|&i| m[i].starts_with("  ret ")) {
            Some(i) => {
                m[i] = m[i].replacen("  ret ", "  ret Int?", 1);
                true
            }
            None => false,
        },
    );
    edit(Class::WrongDecl, &|m| match globals.clone().next() {
        Some(i) => {
            m.remove(i);
            true
        }
        None => false,
    });
    // Expression types.
    let types = section(&lines, "TYPES");
    edit(Class::WrongType, &|m| match types.clone().next() {
        Some(i) => {
            m.remove(i);
            true
        }
        None => false,
    });
    edit(Class::WrongType, &|m| match types.clone().last() {
        Some(i) => {
            let (key, ty) = m[i].rsplit_once(' ').unwrap();
            let other = if ty == "Int" { "String" } else { "Int" };
            m[i] = format!("{key} {other}");
            true
        }
        None => false,
    });
    edit(Class::WrongType, &|m| match types.clone().next() {
        Some(i) => {
            m[i] = shift_span(&m[i], 0).unwrap();
            true
        }
        None => false,
    });
    // Resolutions.
    let res = section(&lines, "RES");
    edit(Class::WrongResolution, &|m| match res.clone().next() {
        Some(i) => {
            m.remove(i);
            true
        }
        None => false,
    });
    edit(Class::WrongResolution, &|m| match res.clone().last() {
        Some(i) => {
            // `R file @s..e what`: the same key, another resolution.
            let parts: Vec<&str> = m[i].splitn(4, ' ').collect();
            let other = if parts[3] == "value" {
                "convert Int"
            } else {
                "value"
            };
            m[i] = format!("{} {} {} {other}", parts[0], parts[1], parts[2]);
            true
        }
        None => false,
    });
    out
}

/// Real Rust dumps of the corpus, mutated in every listed way, are
/// reported as different with the right class; an unchanged dump is equal.
#[test]
fn type_comparator_detects_every_error_class() {
    let all = dumps(false);
    let mut counts: BTreeMap<Class, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for (name, dump) in &all {
        assert_eq!(type_compare::compare(dump, dump), Ok(()));
        for (class, mutant) in mutants(dump) {
            if mutant == *dump {
                wrong.push(format!("{name}: a {class:?} mutant is unchanged"));
                continue;
            }
            match type_compare::compare(&mutant, dump) {
                Ok(()) => wrong.push(format!("{name}: {class:?} mutant compares equal")),
                Err(m) if m.class != class => {
                    wrong.push(format!("{name}: {class:?} mutant reported as {m}"))
                }
                Err(_) => *counts.entry(class).or_default() += 1,
            }
        }
    }
    println!("{} dumps; mutants per class: {counts:?}", all.len());
    assert!(
        wrong.is_empty(),
        "{} misclassified mutants:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    let every = [
        Class::MissingError,
        Class::ExtraError,
        Class::WrongOrder,
        Class::WrongSpan,
        Class::WrongCode,
        Class::WrongArgument,
        Class::WrongSuggestion,
        Class::WrongText,
        Class::StdError,
        Class::WrongDecl,
        Class::WrongType,
        Class::WrongResolution,
    ];
    for class in every {
        let n = counts.get(&class).copied().unwrap_or(0);
        assert!(n >= 10, "only {n} mutants of class {class:?}");
    }
}
