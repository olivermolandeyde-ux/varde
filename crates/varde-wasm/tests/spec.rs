// SPDX-License-Identifier: Apache-2.0
//! The official WebAssembly specification tests, read by our own `.wast`
//! reader (no third-party parser). The corpus in `tests/spec/` comes from
//! `WebAssembly/spec/test/core` (Apache-2.0, see `tests/spec/LICENSE.spec`).
//!
//! First the binary-form assertions: `assert_malformed` must make the
//! decoder fail, and `assert_invalid` must make the validator fail on a
//! module the decoder accepted. Text-form modules (WAT) are counted as
//! skipped until a reader for the text format exists.

use std::path::{Path, PathBuf};

use varde_wasm::{decode, validate};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    LParen,
    RParen,
    Atom(String),
    Str(Vec<u8>),
}

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            b'(' if b.get(i + 1) == Some(&b';') => {
                // A block comment, which may nest.
                let mut depth = 1;
                i += 2;
                while depth > 0 {
                    if b.get(i) == Some(&b'(') && b.get(i + 1) == Some(&b';') {
                        depth += 1;
                        i += 2;
                    } else if b.get(i) == Some(&b';') && b.get(i + 1) == Some(&b')') {
                        depth -= 1;
                        i += 2;
                    } else if i >= b.len() {
                        return Err("unterminated block comment".into());
                    } else {
                        i += 1;
                    }
                }
            }
            b';' if b.get(i + 1) == Some(&b';') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b'"' => {
                i += 1;
                let mut s = Vec::new();
                loop {
                    match b.get(i) {
                        None => return Err("unterminated string".into()),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => {
                            let c = *b.get(i + 1).ok_or("escape at end of file")?;
                            i += 2;
                            match c {
                                b'n' => s.push(b'\n'),
                                b't' => s.push(b'\t'),
                                b'r' => s.push(b'\r'),
                                b'\\' => s.push(b'\\'),
                                b'"' => s.push(b'"'),
                                b'\'' => s.push(b'\''),
                                b'u' => {
                                    // \u{...}
                                    if b.get(i) != Some(&b'{') {
                                        return Err("bad \\u escape".into());
                                    }
                                    i += 1;
                                    let start = i;
                                    while b.get(i).is_some_and(|c| *c != b'}') {
                                        i += 1;
                                    }
                                    let hex = std::str::from_utf8(&b[start..i])
                                        .map_err(|_| "bad \\u escape")?;
                                    i += 1; // }
                                    let c = u32::from_str_radix(hex, 16)
                                        .map_err(|_| "bad \\u escape")?;
                                    let c = char::from_u32(c).ok_or("bad \\u escape")?;
                                    let mut buf = [0; 4];
                                    s.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                                }
                                _ => {
                                    let hi = (c as char)
                                        .to_digit(16)
                                        .ok_or_else(|| format!("bad escape \\{c}"))?;
                                    let lo = (b.get(i).copied().ok_or("short hex escape")? as char)
                                        .to_digit(16)
                                        .ok_or("short hex escape")?;
                                    i += 1;
                                    s.push((hi * 16 + lo) as u8);
                                }
                            }
                        }
                        Some(c) => {
                            s.push(*c);
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Str(s));
            }
            _ => {
                let start = i;
                while i < b.len()
                    && !matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | b'(' | b')' | b'"')
                {
                    i += 1;
                }
                out.push(Tok::Atom(src[start..i].to_string()));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
enum S {
    Atom(String),
    Str(Vec<u8>),
    List(Vec<S>),
}

fn parse(tokens: &[Tok]) -> Result<Vec<S>, String> {
    fn one(tokens: &[Tok], at: &mut usize) -> Result<S, String> {
        match tokens.get(*at).ok_or("unexpected end of file")? {
            Tok::Atom(a) => {
                *at += 1;
                Ok(S::Atom(a.clone()))
            }
            Tok::Str(s) => {
                *at += 1;
                Ok(S::Str(s.clone()))
            }
            Tok::RParen => Err("unexpected )".into()),
            Tok::LParen => {
                *at += 1;
                let mut items = Vec::new();
                loop {
                    match tokens.get(*at) {
                        Some(Tok::RParen) => {
                            *at += 1;
                            return Ok(S::List(items));
                        }
                        None => return Err("unexpected end of file in list".into()),
                        _ => items.push(one(tokens, at)?),
                    }
                }
            }
        }
    }
    let mut at = 0;
    let mut out = Vec::new();
    while at < tokens.len() {
        out.push(one(tokens, &mut at)?);
    }
    Ok(out)
}

/// The bytes of `(module $id? binary "…" …)`, or `None` for a text module.
fn module_bytes(module: &S) -> Option<Vec<u8>> {
    let S::List(items) = module else { return None };
    if items.first() != Some(&S::Atom("module".into())) {
        return None;
    }
    let mut i = 1;
    if let Some(S::Atom(a)) = items.get(i)
        && a.starts_with('$')
    {
        i += 1;
    }
    match items.get(i) {
        Some(S::Atom(kind)) if kind == "binary" => {
            let mut bytes = Vec::new();
            for item in &items[i + 1..] {
                match item {
                    S::Str(s) => bytes.extend_from_slice(s),
                    _ => return None,
                }
            }
            Some(bytes)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Results {
    malformed: usize,
    invalid: usize,
    modules: usize,
    skipped: usize,
    /// Modules the MVP decoder refuses because they use a feature from
    /// after the MVP (reference types, SIMD); counted, not run.
    unsupported: usize,
    failures: Vec<String>,
}

fn unsupported(e: &varde_wasm::Error) -> bool {
    use varde_wasm::ErrorKind as K;
    match e.kind {
        K::UnsupportedElement(_)
        | K::UnsupportedData(_)
        | K::UnsupportedTable(_)
        | K::UnsupportedSection(_)
        | K::UnsupportedOpcode(_)
        | K::UnsupportedBlockType(_) => true,
        // v128, funcref/externref and the reference-types abbreviations.
        K::BadValType(0x7b | 0x70 | 0x6f | 0x6e | 0x64 | 0x63) => true,
        _ => false,
    }
}

fn run_file(path: &Path) -> Results {
    let mut r = Results::default();
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let src = std::fs::read_to_string(path).expect("readable .wast");
    let forms = match lex(&src).and_then(|t| parse(&t)) {
        Ok(f) => f,
        Err(e) => {
            r.failures
                .push(format!("{name}: cannot read the file: {e}"));
            return r;
        }
    };
    for (i, form) in forms.iter().enumerate() {
        let S::List(items) = form else {
            r.skipped += 1;
            continue;
        };
        let Some(S::Atom(head)) = items.first() else {
            r.skipped += 1;
            continue;
        };
        let module = items.iter().find(|s| matches!(s, S::List(_)));
        match head.as_str() {
            "module" => match module_bytes(form) {
                Some(bytes) => match decode(&bytes) {
                    Err(e) if unsupported(&e) => {
                        r.unsupported += 1;
                        r.skipped += 1;
                    }
                    Err(e) => r.failures.push(format!("{name}#{i}: module rejected: {e}")),
                    Ok(m) => match validate(&m) {
                        Ok(()) => r.modules += 1,
                        Err(e) => r.failures.push(format!("{name}#{i}: module rejected: {e}")),
                    },
                },
                None => r.skipped += 1,
            },
            "assert_malformed" => match module.and_then(module_bytes) {
                Some(bytes) => {
                    r.malformed += 1;
                    if decode(&bytes).is_ok() {
                        let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
                        r.failures.push(format!(
                            "{name}#{i}: malformed module was accepted: {}",
                            hex.join(" ")
                        ));
                    }
                }
                None => r.skipped += 1,
            },
            "assert_invalid" => match module.and_then(module_bytes) {
                Some(bytes) => match decode(&bytes) {
                    Err(e) if unsupported(&e) => {
                        r.unsupported += 1;
                        r.skipped += 1;
                    }
                    Err(e) => r.failures.push(format!(
                        "{name}#{i}: invalid module failed to decode: {e:?}"
                    )),
                    Ok(m) => {
                        r.invalid += 1;
                        if validate(&m).is_ok() {
                            r.failures
                                .push(format!("{name}#{i}: invalid module was accepted"));
                        }
                    }
                },
                None => r.skipped += 1,
            },
            _ => r.skipped += 1,
        }
    }
    r
}

fn corpus() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/spec");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/spec exists")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "wast"))
        .collect();
    files.sort();
    files
}

#[test]
fn malformed_and_invalid_modules_are_rejected() {
    let mut all = Results::default();
    let mut per_file = Vec::new();
    for path in corpus() {
        let r = run_file(&path);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        per_file.push(format!(
            "{name}: {} malformed, {} invalid, {} modules, {} skipped ({} outside the MVP), {} failures",
            r.malformed,
            r.invalid,
            r.modules,
            r.skipped,
            r.unsupported,
            r.failures.len()
        ));
        all.malformed += r.malformed;
        all.invalid += r.invalid;
        all.modules += r.modules;
        all.unsupported += r.unsupported;
        all.skipped += r.skipped;
        all.failures.extend(r.failures);
    }
    for line in &per_file {
        println!("{line}");
    }
    println!(
        "spec: {} malformed, {} invalid, {} modules ran; {} skipped ({} outside the MVP, the rest WAT text)",
        all.malformed, all.invalid, all.modules, all.skipped, all.unsupported
    );
    assert!(
        all.failures.is_empty(),
        "{} failures:\n{}",
        all.failures.len(),
        all.failures.join("\n")
    );
    assert!(
        all.malformed >= 600,
        "the corpus ran too few assertions: {} malformed",
        all.malformed
    );
}
