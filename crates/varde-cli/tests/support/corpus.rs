// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The V10.3 parser corpus (plan v10.3 §8.6).
//!
//! The base corpus is the same set of sources as the V10.2 lexer test:
//! `examples/`, `tests/parse/ok`, `tests/parse/err`, `tests/run` and the four
//! synthetic cases. `lexer_varde.rs` keeps its own copy and is not changed.
//! The extra corpus adds the `varde` blocks of `docs/spec.md`, the compiler
//! written in Varde, the standard library, the app template and the stage0
//! probes. Every source group has a lower bound that can only be raised.

use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// One source in the corpus: `group/name` and its text.
#[derive(Clone)]
pub struct Source {
    pub group: &'static str,
    pub name: String,
    pub text: String,
}

/// The four synthetic cases of the V10.2 lexer corpus, unchanged.
pub const SYNTHETIC: [(&str, &str); 4] = [
    (
        "synthetic/numeric_boundaries",
        "0 1_000 0xff 0b1010 0o17 3.14 1e9 2.5e-3 1_2.3_4e+5_6 18446744073709551615 18446744073709551616 0xffffffffffffffff 0x10000000000000000 0x",
    ),
    (
        "synthetic/multibyte_unknown_escape",
        "Z\n名_0x0>a?0b^{ 0>\"\\å名{,<>\"\\;名//let0språk+",
    ),
    (
        "synthetic/envelope_as_source",
        "VARDESRC/1\n3 1\npkg3 6\nsrcabc",
    ),
    (
        "synthetic/comments_and_directive",
        "#språk norsk // kommentar\n/* a /* b */ c */ hvis sann {\n    名(\"\\u{1F600}\")\n}\n",
    ),
];

/// Lower bounds per group (plan §8.6). They may only be raised.
/// Raised to the counts at the end of V10.3 (V10.3.9).
pub const MINIMUM: [(&str, usize); 9] = [
    ("examples", 22),
    ("tests/parse/ok", 110),
    ("tests/parse/err", 295),
    ("tests/run", 49),
    ("synthetic", 4),
    ("spec", 11),
    ("compiler", 13),
    ("std", 2),
    ("templates/app", 1),
];

/// Minimum number of stage0 probes (V10.3.0 delivered 22, V10.3 ends
/// with 23).
pub const MINIMUM_STAGE0: usize = 23;

fn varde_files(dir: &str, group: &'static str) -> Vec<Source> {
    let path = root().join(dir);
    let entries = std::fs::read_dir(&path).unwrap_or_else(|_| panic!("{dir}/"));
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let name = format!("{dir}/{}", path.file_name().unwrap().to_string_lossy());
        let text = std::fs::read_to_string(&path).expect("readable source");
        found.push(Source { group, name, text });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The 257 sources of the V10.2 lexer corpus.
pub fn base() -> Vec<Source> {
    let mut found = Vec::new();
    for (dir, group) in [
        ("examples", "examples"),
        ("tests/parse/ok", "tests/parse/ok"),
        ("tests/parse/err", "tests/parse/err"),
        ("tests/run", "tests/run"),
    ] {
        found.extend(varde_files(dir, group));
    }
    for (name, text) in SYNTHETIC {
        found.push(Source {
            group: "synthetic",
            name: name.to_string(),
            text: text.to_string(),
        });
    }
    found
}

/// The ```varde blocks of `docs/spec.md`, in document order.
pub fn spec_blocks() -> Vec<Source> {
    let spec = std::fs::read_to_string(root().join("docs/spec.md")).expect("docs/spec.md");
    let mut found = Vec::new();
    let mut rest = spec.as_str();
    while let Some(at) = rest.find("```varde\n") {
        let body = &rest[at + "```varde\n".len()..];
        let end = body.find("```").expect("closed varde block");
        found.push(Source {
            group: "spec",
            name: format!("spec/block{:02}", found.len() + 1),
            text: body[..end].to_string(),
        });
        rest = &body[end + 3..];
    }
    found
}

/// Sources outside the lexer corpus (plan §8.6, point 2).
pub fn extra() -> Vec<Source> {
    let mut found = spec_blocks();
    found.extend(varde_files("compiler", "compiler"));
    found.extend(varde_files("std", "std"));
    found.extend(varde_files("templates/app", "templates/app"));
    found.extend(varde_files("tests/stage0", "tests/stage0"));
    found
}

/// The type checker's table-driven cases (plan v10.4 §5).
pub fn check_cases() -> Vec<Source> {
    let mut found = varde_files("tests/check/ok", "tests/check/ok");
    found.extend(varde_files("tests/check/err", "tests/check/err"));
    found
}

/// Base plus extra corpus.
pub fn full() -> Vec<Source> {
    let mut found = base();
    found.extend(extra());
    found
}

/// Counts per group, checked against `MINIMUM` and `MINIMUM_STAGE0`.
pub fn check_minimum(sources: &[Source]) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for s in sources {
        match counts.iter_mut().find(|(g, _)| g == s.group) {
            Some((_, n)) => *n += 1,
            None => counts.push((s.group.to_string(), 1)),
        }
    }
    let count = |group: &str| {
        counts
            .iter()
            .find(|(g, _)| g == group)
            .map_or(0, |(_, n)| *n)
    };
    for (group, minimum) in MINIMUM {
        assert!(
            count(group) >= minimum,
            "corpus group {group} has {} sources, fewer than {minimum}",
            count(group)
        );
    }
    assert!(
        count("tests/stage0") >= MINIMUM_STAGE0,
        "corpus group tests/stage0 has {} sources, fewer than {MINIMUM_STAGE0}",
        count("tests/stage0")
    );
    counts
}

/// Runs `f` on a thread with a 256 MiB stack. The Rust dumper and the
/// generator are recursive test tools; corpus files with height 1 000 need
/// more than the 2 MiB of a test thread in debug builds.
pub fn big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(f)
        .expect("thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}
