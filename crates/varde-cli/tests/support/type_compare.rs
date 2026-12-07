// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Compares two canonical type-checker dumps (plan v10.4 §4, D108).
//!
//! Pass or fail is decided only by exact text equality. When the dumps
//! differ, the comparator names the class of the first difference, section
//! by section in dump order: the user's errors (with the classes of the
//! parser comparator in `compare.rs`), the library's errors, the
//! declarations and names, the expression types and the resolutions.

use crate::compare;

/// Why two type dumps differ.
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
    /// The standard library's errors differ (both should be empty).
    StdError,
    /// A declaration, a global name or a module differs.
    WrongDecl,
    /// An expression type is missing, extra or different.
    WrongType,
    /// A resolution is missing, extra or different.
    WrongResolution,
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

/// The section headers, in dump order, with the class of a difference in
/// each (the user's errors are classified by `compare.rs`).
const SECTIONS: [(&str, Class); 6] = [
    ("ERRORS", Class::WrongText),
    ("STD_ERRORS", Class::StdError),
    ("DECLS", Class::WrongDecl),
    ("GLOBALS", Class::WrongDecl),
    ("TYPES", Class::WrongType),
    ("RES", Class::WrongResolution),
];

/// The header of section `name` and its lines (empty if missing).
fn section<'d>(dump: &'d str, name: &str) -> (Option<&'d str>, Vec<&'d str>) {
    let header = format!("{name} ");
    let mut lines = dump.lines();
    let Some(head) = lines.find(|l| {
        l.strip_prefix(&header)
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
    }) else {
        return (None, Vec::new());
    };
    let is_header = |l: &str| {
        SECTIONS.iter().any(|(n, _)| {
            l.strip_prefix(n)
                .and_then(|r| r.strip_prefix(' '))
                .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    (Some(head), lines.take_while(|l| !is_header(l)).collect())
}

fn from_parser(class: compare::Class) -> Class {
    match class {
        compare::Class::MissingError => Class::MissingError,
        compare::Class::ExtraError => Class::ExtraError,
        compare::Class::WrongOrder => Class::WrongOrder,
        compare::Class::WrongSpan => Class::WrongSpan,
        compare::Class::WrongCode => Class::WrongCode,
        compare::Class::WrongArgument => Class::WrongArgument,
        compare::Class::WrongSuggestion => Class::WrongSuggestion,
        compare::Class::WrongText => Class::WrongText,
        // The error section has no tree lines; a line that is not an
        // `ERR` line is a broken error line.
        compare::Class::TreeStructure | compare::Class::TreeValue | compare::Class::TreeSpan => {
            Class::WrongText
        }
    }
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
    let mismatch = |class, e: &str, a: &str| Mismatch {
        class,
        line: line_of(e),
        expected: e.to_string(),
        actual: a.to_string(),
    };
    for (name, class) in SECTIONS {
        let (ha, la) = section(actual, name);
        let (he, le) = section(expected, name);
        if name == "ERRORS" {
            let join = |h: Option<&str>, l: &[&str]| {
                let mut s = h.map_or(String::new(), |h| format!("{h}\n"));
                for line in l {
                    s.push_str(line);
                    s.push('\n');
                }
                s
            };
            if let Err(m) = compare::compare(&join(ha, &la), &join(he, &le)) {
                return Err(mismatch(from_parser(m.class), &m.expected, &m.actual));
            }
            continue;
        }
        if let Some(i) = (0..la.len().max(le.len())).find(|&i| la.get(i) != le.get(i)) {
            let e = le.get(i).copied().unwrap_or("<missing>");
            let a = la.get(i).copied().unwrap_or("<missing>");
            return Err(mismatch(class, e, a));
        }
        if ha != he {
            return Err(mismatch(
                class,
                he.unwrap_or("<missing>"),
                ha.unwrap_or("<missing>"),
            ));
        }
    }
    // Every section agrees; the difference is outside them (a stray line
    // before the first header).
    let n = actual.lines().count().max(expected.lines().count());
    let i = (0..n)
        .find(|&i| actual.lines().nth(i) != expected.lines().nth(i))
        .unwrap_or(0);
    Err(mismatch(
        Class::WrongText,
        expected.lines().nth(i).unwrap_or("<missing>"),
        actual.lines().nth(i).unwrap_or("<missing>"),
    ))
}
