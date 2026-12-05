// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Compares two canonical parse dumps (plan v10.3 §8.3 and §8.4).
//!
//! Pass or fail is decided only by exact text equality. When the dumps
//! differ, the comparator names the class of the first difference, to help
//! debugging: the error list is compared first (aligned by code and span),
//! then the tree (structure, then values, then spans).
//!
//! A dump is `ERRORS n`, the `ERR` lines, then `FILE …` and the tree lines
//! written by `support/ast_dump.rs` (and by `compiler/ast_dump.varde`).

/// Why two dumps differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// Rust reports an error Varde does not.
    MissingError,
    /// Varde reports an error Rust does not.
    ExtraError,
    /// The same errors in another order.
    WrongOrder,
    /// An error at another span or position.
    WrongSpan,
    /// An error with another code.
    WrongCode,
    /// An error with other arguments.
    WrongArgument,
    /// An error with another suggestion.
    WrongSuggestion,
    /// An error with another English or Norwegian text.
    WrongText,
    /// A node or record missing, extra, of another kind, or moved.
    TreeStructure,
    /// A field of the tree with another value (flag, name, number, text).
    TreeValue,
    /// A span in the tree.
    TreeSpan,
}

/// The first difference: its class, the line number (1-based, in the
/// expected dump) and the two lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub class: Class,
    pub line: usize,
    pub expected: String,
    pub actual: String,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:?} at line {}\n  expected (Rust): {}\n  actual (Varde):  {}",
            self.class, self.line, self.expected, self.actual
        )
    }
}

/// The fields of an `ERR` line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ErrLine {
    code: String,
    position: String,
    span: String,
    args: String,
    sugg: String,
    en: String,
    no: String,
}

/// Splits an `ERR` line into its fields. The quoted fields never contain an
/// unescaped `"`, so the separators can be found from the left.
fn err_line(line: &str) -> Option<ErrLine> {
    let rest = line.strip_prefix("ERR ")?;
    let (code, rest) = rest.split_once(' ')?;
    let (position, rest) = rest.split_once(' ')?;
    let (span, rest) = rest.split_once(" args=")?;
    let (args, rest) = rest.split_once(" sugg=")?;
    let (sugg, rest) = rest.split_once(" en=")?;
    let (en, no) = rest.rsplit_once(" no=")?;
    Some(ErrLine {
        code: code.into(),
        position: position.into(),
        span: span.into(),
        args: args.into(),
        sugg: sugg.into(),
        en: en.into(),
        no: no.into(),
    })
}

/// `@a..b` spans and `"…"@a..b` identifiers lose their numbers.
fn without_spans(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '@' {
            while chars
                .peek()
                .is_some_and(|d| d.is_ascii_digit() || *d == '.')
            {
                chars.next();
            }
        }
    }
    out
}

/// The shape of a tree line: its indentation, label and tag (the first
/// word of the text), without values or spans.
fn skeleton(line: &str) -> String {
    let indent = line.len() - line.trim_start().len();
    let trimmed = line.trim_start();
    match trimmed.split_once(": ") {
        Some((label, text)) => {
            let tag = text.split(' ').next().unwrap_or("");
            format!("{indent} {label}: {tag}")
        }
        None => format!("{indent} {}", trimmed.split(' ').next().unwrap_or("")),
    }
}

fn split(dump: &str) -> (Vec<&str>, Vec<&str>) {
    let mut errors = Vec::new();
    let mut tree = Vec::new();
    for line in dump.lines() {
        if line.starts_with("ERR ") {
            errors.push(line);
        } else if !line.starts_with("ERRORS ") {
            tree.push(line);
        }
    }
    (errors, tree)
}

/// `Ok` when `actual` equals `expected` exactly; otherwise the class of the
/// first difference.
pub fn compare(actual: &str, expected: &str) -> Result<(), Mismatch> {
    if actual == expected {
        return Ok(());
    }
    let line_of = |text: &str| {
        expected
            .lines()
            .position(|l| l == text)
            .map_or(0, |i| i + 1)
    };
    let (ea, ta) = split(actual);
    let (ee, te) = split(expected);
    let mismatch = |class, expected: &str, actual: &str| Mismatch {
        class,
        line: line_of(expected),
        expected: expected.to_string(),
        actual: actual.to_string(),
    };

    // ---- errors
    let key = |l: &str| err_line(l).map(|e| (e.code, e.span));
    if ea.len() < ee.len() {
        let missing = ee
            .iter()
            .find(|e| !ea.iter().any(|a| key(a) == key(e)))
            .or_else(|| ee.iter().zip(&ea).find(|(e, a)| e != a).map(|(e, _)| e))
            .unwrap_or(&ee[ee.len() - 1]);
        return Err(mismatch(Class::MissingError, missing, "<none>"));
    }
    if ea.len() > ee.len() {
        let extra = ea
            .iter()
            .find(|a| !ee.iter().any(|e| key(e) == key(a)))
            .or_else(|| ea.iter().zip(&ee).find(|(a, e)| a != e).map(|(a, _)| a))
            .unwrap_or(&ea[ea.len() - 1]);
        return Err(mismatch(Class::ExtraError, "<none>", extra));
    }
    if let Some(i) = (0..ee.len()).find(|&i| ea[i] != ee[i]) {
        let mut sa = ea.clone();
        let mut se = ee.clone();
        sa.sort_unstable();
        se.sort_unstable();
        if sa == se {
            return Err(mismatch(Class::WrongOrder, ee[i], ea[i]));
        }
        let (Some(a), Some(e)) = (err_line(ea[i]), err_line(ee[i])) else {
            return Err(mismatch(Class::WrongText, ee[i], ea[i]));
        };
        let class = if a.code != e.code {
            Class::WrongCode
        } else if a.span != e.span || a.position != e.position {
            Class::WrongSpan
        } else if a.args != e.args {
            Class::WrongArgument
        } else if a.sugg != e.sugg {
            Class::WrongSuggestion
        } else {
            Class::WrongText
        };
        return Err(mismatch(class, ee[i], ea[i]));
    }

    // The error lines agree; the count in the header must too.
    let header = |d: &str| {
        d.lines()
            .find(|l| l.starts_with("ERRORS "))
            .map(str::to_string)
    };
    let (ha, he) = (header(actual), header(expected));
    if ha != he {
        let count = |h: &Option<String>| {
            h.as_deref()
                .and_then(|h| h["ERRORS ".len()..].parse::<usize>().ok())
                .unwrap_or(0)
        };
        let class = if count(&ha) < count(&he) {
            Class::MissingError
        } else {
            Class::ExtraError
        };
        let (e, a) = (he.unwrap_or_default(), ha.unwrap_or_default());
        return Err(mismatch(class, &e, &a));
    }

    // ---- tree: structure first, then values, then spans
    let first = |f: &dyn Fn(&str) -> String| {
        let n = ta.len().max(te.len());
        (0..n).find(|&i| ta.get(i).map(|l| f(l)) != te.get(i).map(|l| f(l)))
    };
    let at = |i: usize| {
        (
            te.get(i).copied().unwrap_or("<missing>"),
            ta.get(i).copied().unwrap_or("<missing>"),
        )
    };
    if let Some(i) = first(&skeleton) {
        let (e, a) = at(i);
        return Err(mismatch(Class::TreeStructure, e, a));
    }
    if let Some(i) = first(&without_spans) {
        let (e, a) = at(i);
        return Err(mismatch(Class::TreeValue, e, a));
    }
    let i = first(&|l: &str| l.to_string()).unwrap_or(0);
    let (e, a) = at(i);
    Err(mismatch(Class::TreeSpan, e, a))
}
