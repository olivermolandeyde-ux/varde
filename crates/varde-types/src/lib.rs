// SPDX-License-Identifier: Apache-2.0
//! Semantic checks for Varde.
//!
//! The parser accepts the whole language; this stage still only accepts the
//! V0 subset (functions without parameters, calls, `print("text")`) and
//! reports everything else as not supported yet. The real checker is V3.

pub mod body;
mod check;
pub mod env;
mod exhaust;
mod expr;
pub mod ty;

pub use check::{Checked, USER, check_program, std_file};

/// How far `candidate` is from `word`, if it is close enough to suggest.
/// The length check comes first, so a very long misspelled name costs
/// nothing (the fuzzer found 40 000-character names).
pub(crate) fn near(word: &str, candidate: &str) -> Option<usize> {
    let (a, b) = (word.chars().count(), candidate.chars().count());
    let limit = (a / 3).max(1);
    if a < 3 || a.abs_diff(b) > limit {
        return None;
    }
    let d = varde_syntax::edit_distance(word, candidate);
    (d > 0 && d <= limit).then_some(d)
}

use std::collections::HashMap;
use varde_syntax::{
    Arg, Diagnostic, Expr, ExprKind, File, FnDecl, FnMods, Item, ItemKind, Span, Stmt, StrPart,
};

/// Name of the built-in that writes a line to the default log.
pub const PRINT: &str = "print";

/// A statement of the form `name(args)`.
pub struct SimpleCall<'a> {
    pub name: &'a str,
    pub name_span: Span,
    pub span: Span,
    pub args: &'a [Arg],
}

/// The function in `item`, if it is one the compiler can generate code for.
pub fn simple_fn(item: &Item) -> Option<&FnDecl> {
    let ItemKind::Fn(f) = &item.kind else {
        return None;
    };
    let plain = item.attrs.is_empty()
        && !item.public
        && f.mods == FnMods::default()
        && f.generics.is_empty()
        && f.params.is_empty()
        && !f.throws
        && f.ret.is_none();
    plain.then_some(f)
}

/// `stmt` as a plain call, if it is one.
pub fn simple_call(stmt: &Stmt) -> Option<SimpleCall<'_>> {
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Call {
                callee,
                args,
                trailing: None,
            },
        span,
    }) = stmt
    else {
        return None;
    };
    let ExprKind::Ident(name) = &callee.kind else {
        return None;
    };
    Some(SimpleCall {
        name,
        name_span: callee.span,
        span: *span,
        args,
    })
}

/// The text of `arg` if it is an unnamed string literal without interpolation.
pub fn literal_text(arg: &Arg) -> Option<String> {
    let ExprKind::Str(parts) = &arg.value.kind else {
        return None;
    };
    if arg.name.is_some() {
        return None;
    }
    parts
        .iter()
        .map(|part| match part {
            StrPart::Text(text) => Some(text.as_str()),
            StrPart::Expr(_) => None,
        })
        .collect()
}

/// Reports every semantic error in `file`.
pub fn check(file: &File) -> Result<(), Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let unsupported = "is valid Varde, but the compiler cannot generate code for it yet";
    if let Some(import) = file.imports.first() {
        errors.push(Diagnostic::new(
            import.path[0].span,
            format!("'import' {unsupported}"),
        ));
    }
    let mut funcs: HashMap<&str, &FnDecl> = HashMap::new();
    for item in &file.items {
        let Some(f) = simple_fn(item) else {
            let at = Span {
                start: item.span.start,
                end: item.span.start,
            };
            errors.push(Diagnostic::new(
                at,
                format!("this declaration {unsupported}"),
            ));
            continue;
        };
        if f.name.name == PRINT {
            errors.push(Diagnostic::new(
                f.name.span,
                "'print' is built in and cannot be redefined",
            ));
        } else if funcs.insert(&f.name.name, f).is_some() {
            errors.push(Diagnostic::new(
                f.name.span,
                format!("function '{}' is defined more than once", f.name.name),
            ));
        }
    }
    if !funcs.contains_key("main") {
        let end = Span { start: 0, end: 0 };
        errors.push(Diagnostic::new(
            end,
            "no 'main' function; add: fn main() { }",
        ));
    }
    for f in file.items.iter().filter_map(simple_fn) {
        for stmt in f.body.iter().flat_map(|b| &b.stmts) {
            let Some(call) = simple_call(stmt) else {
                errors.push(Diagnostic::new(
                    f.name.span,
                    format!(
                        "function '{}' has a statement that {unsupported}",
                        f.name.name
                    ),
                ));
                break;
            };
            if call.name == PRINT {
                if call.args.len() != 1 {
                    errors.push(Diagnostic::new(
                        call.span,
                        "'print' takes exactly one string",
                    ));
                } else if literal_text(&call.args[0]).is_none() {
                    errors.push(Diagnostic::new(
                        call.args[0].value.span,
                        format!("this argument to 'print' {unsupported}; use a plain string"),
                    ));
                }
            } else if !funcs.contains_key(call.name) {
                errors.push(Diagnostic::new(
                    call.name_span,
                    format!("unknown function '{}'", call.name),
                ));
            } else if !call.args.is_empty() {
                errors.push(Diagnostic::new(
                    call.span,
                    format!("function '{}' takes no arguments", call.name),
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
