// SPDX-License-Identifier: Apache-2.0
//! Intermediate representation between the checked AST and code generation.

use std::collections::HashMap;
use varde_syntax::{Diagnostic, Expr, Program, Stmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// Deduplicated string constants.
    pub strings: Vec<String>,
    pub funcs: Vec<Func>,
    /// Index into `funcs` of the entry point.
    pub main: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Func {
    pub name: String,
    pub body: Vec<Inst>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inst {
    /// Write `strings[n]` as one line to the default log.
    Log(usize),
    /// Call `funcs[n]`.
    Call(usize),
}

/// Lowers a program that has passed `varde_types::check`.
/// Unresolved names are reported instead of panicking, so an unchecked
/// program is still safe to pass in.
pub fn lower(program: &Program) -> Result<Module, Diagnostic> {
    let index: HashMap<&str, usize> = program
        .funcs
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.name.as_str(), i))
        .collect();
    let mut strings: Vec<String> = Vec::new();
    let mut interned: HashMap<&str, usize> = HashMap::new();
    let mut funcs = Vec::new();
    for f in &program.funcs {
        let mut body = Vec::new();
        for Stmt::Call(call) in &f.body {
            if let Some(&target) = index.get(call.callee.name.as_str()) {
                body.push(Inst::Call(target));
                continue;
            }
            for Expr::Str { value, .. } in &call.args {
                let id = *interned.entry(value.as_str()).or_insert_with(|| {
                    strings.push(value.clone());
                    strings.len() - 1
                });
                body.push(Inst::Log(id));
            }
            if call.callee.name != "print" {
                let msg = format!("unknown function '{}'", call.callee.name);
                return Err(Diagnostic::new(call.callee.span, msg));
            }
        }
        funcs.push(Func {
            name: f.name.name.clone(),
            body,
        });
    }
    let main = index.get("main").copied();
    let none = varde_syntax::Span { start: 0, end: 0 };
    let main = main.ok_or_else(|| Diagnostic::new(none, "no 'main' function"))?;
    Ok(Module {
        strings,
        funcs,
        main,
    })
}
