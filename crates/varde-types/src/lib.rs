// SPDX-License-Identifier: Apache-2.0
//! Semantic checks for Varde. V0: names and argument counts only.

use std::collections::HashMap;
use varde_syntax::{Diagnostic, Expr, Program, Span, Stmt};

/// Name of the built-in that writes a line to the default log.
pub const PRINT: &str = "print";

/// Reports every semantic error in `program`.
pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let mut funcs: HashMap<&str, Span> = HashMap::new();
    for f in &program.funcs {
        if f.name.name == PRINT {
            errors.push(Diagnostic::new(
                f.name.span,
                "'print' is built in and cannot be redefined",
            ));
        } else if funcs.insert(&f.name.name, f.name.span).is_some() {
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
    for f in &program.funcs {
        for Stmt::Call(call) in &f.body {
            let name = call.callee.name.as_str();
            if name == PRINT {
                if !matches!(call.args.as_slice(), [Expr::Str { .. }]) {
                    errors.push(Diagnostic::new(
                        call.span,
                        "'print' takes exactly one string",
                    ));
                }
            } else if !funcs.contains_key(name) {
                errors.push(Diagnostic::new(
                    call.callee.span,
                    format!("unknown function '{name}'"),
                ));
            } else if !call.args.is_empty() {
                errors.push(Diagnostic::new(
                    call.span,
                    format!("function '{name}' takes no arguments"),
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
