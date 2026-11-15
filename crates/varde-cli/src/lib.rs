// SPDX-License-Identifier: Apache-2.0
//! The compiler driver behind the `varde` tool.

use varde_syntax::{Diagnostic, Span};

/// Parses and type-checks `src`. Returns every error, in source order.
pub fn check(src: &str) -> Result<varde_syntax::File, Vec<Diagnostic>> {
    let (program, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return Err(errors);
    }
    let checked = varde_types::check_program(&program);
    if let Some(d) = checked.std_errors.first() {
        let message = format!(
            "internal compiler error in the standard library: {}",
            d.message
        );
        return Err(vec![Diagnostic::new(Span { start: 0, end: 0 }, message)]);
    }
    if !checked.errors.is_empty() {
        return Err(checked.errors);
    }
    drop(checked);
    Ok(program)
}

/// Compiles Varde source text to a WebAssembly module.
pub fn compile(src: &str) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let program = check(src)?;
    // Code generation still covers only the V0 subset (docs/STUBS.md).
    varde_types::check(&program)?;
    let module = varde_ir::lower(&program).map_err(|e| vec![e])?;
    Ok(varde_wasmgen::emit(&varde_ir::to_ir(&module)))
}
