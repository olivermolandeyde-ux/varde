// SPDX-License-Identifier: Apache-2.0
//! Intermediate representation between the checked AST and code generation.

pub mod builder;
pub mod ir;
pub mod rt;

use std::collections::HashMap;
use varde_syntax::{Diagnostic, File, Span};
use varde_types::{PRINT, literal_text, simple_call, simple_fn};

/// The V0 instructions, kept until the full lowering replaces them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V0Module {
    /// Deduplicated string constants.
    pub strings: Vec<String>,
    pub funcs: Vec<V0Func>,
    /// Index into `funcs` of the entry point.
    pub main: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V0Func {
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

/// Builds the WebAssembly-shaped module for a V0 program.
pub fn to_ir(m: &V0Module) -> ir::Module {
    use ir::{Func, FuncId, Import, Instr, ValType};
    let mut module = ir::Module {
        imports: vec![Import {
            module: varde_rt::HOST_MODULE.into(),
            name: varde_rt::LOG_WRITE.into(),
            params: vec![ValType::I32; 3],
            results: vec![],
        }],
        memory_export: Some(varde_rt::MEMORY.into()),
        ..ir::Module::default()
    };
    let addrs: Vec<u32> = m
        .strings
        .iter()
        .map(|s| module.add_data(s.as_bytes()))
        .collect();
    module.memory_pages = (ir::DATA_BASE as usize + module.data.len()).div_ceil(65536) as u32;
    for (i, f) in m.funcs.iter().enumerate() {
        let mut body = Vec::new();
        for inst in &f.body {
            match *inst {
                Inst::Log(s) => body.extend([
                    Instr::I32Const(varde_rt::LOG_HANDLE),
                    Instr::I32Const(addrs[s] as i32),
                    Instr::I32Const(m.strings[s].len() as i32),
                    Instr::CallImport(0),
                ]),
                Inst::Call(t) => body.push(Instr::Call(FuncId(t as u32))),
            }
        }
        let export = (i == m.main).then(|| varde_rt::ENTRY.to_string());
        module.add_func(Func {
            name: f.name.clone(),
            params: vec![],
            results: vec![],
            locals: vec![],
            body,
            export,
        });
    }
    module
}

/// Lowers a file that has passed `varde_types::check`.
/// Anything outside the supported subset is reported instead of panicking,
/// so an unchecked file is still safe to pass in.
pub fn lower(file: &File) -> Result<V0Module, Diagnostic> {
    let start = Span { start: 0, end: 0 };
    let decls: Vec<_> = file.items.iter().filter_map(simple_fn).collect();
    if decls.len() != file.items.len() || !file.imports.is_empty() {
        return Err(Diagnostic::new(
            start,
            "file uses declarations that are not supported yet",
        ));
    }
    let index: HashMap<&str, usize> = decls
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.name.as_str(), i))
        .collect();
    let mut strings: Vec<String> = Vec::new();
    let mut interned: HashMap<String, usize> = HashMap::new();
    let mut funcs = Vec::new();
    for f in &decls {
        let mut body = Vec::new();
        for stmt in f.body.iter().flat_map(|b| &b.stmts) {
            let unsupported = || Diagnostic::new(f.name.span, "statement is not supported yet");
            let call = simple_call(stmt).ok_or_else(unsupported)?;
            if let Some(&target) = index.get(call.name) {
                body.push(Inst::Call(target));
            } else if call.name == PRINT {
                for arg in call.args {
                    let text = literal_text(arg).ok_or_else(unsupported)?;
                    let next = strings.len();
                    let id = *interned.entry(text).or_insert_with_key(|text| {
                        strings.push(text.clone());
                        next
                    });
                    body.push(Inst::Log(id));
                }
            } else {
                let msg = format!("unknown function '{}'", call.name);
                return Err(Diagnostic::new(call.name_span, msg));
            }
        }
        funcs.push(V0Func {
            name: f.name.name.clone(),
            body,
        });
    }
    let main = index.get("main").copied();
    let main = main.ok_or_else(|| Diagnostic::new(start, "no 'main' function"))?;
    Ok(V0Module {
        strings,
        funcs,
        main,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use varde_syntax::parse;

    #[test]
    fn lowers_calls_and_deduplicates_strings() {
        let src = "fn a() { print(\"x\"); print(\"y\"); print(\"x\"); main() }\nfn main() { a() }";
        let module = lower(&parse(src).unwrap()).unwrap();
        assert_eq!(module.strings, ["x", "y"]);
        assert_eq!(module.main, 1);
        assert_eq!(
            module.funcs[0].body,
            [Inst::Log(0), Inst::Log(1), Inst::Log(0), Inst::Call(1)]
        );
        assert_eq!(module.funcs[1].body, [Inst::Call(0)]);
    }

    #[test]
    fn unchecked_programs_give_errors_not_panics() {
        assert!(lower(&parse("fn a() {}").unwrap()).is_err());
        let err = lower(&parse("fn main() { nope(\"x\") }").unwrap()).unwrap_err();
        assert_eq!(err.message, "unknown function 'nope'");
    }
}
