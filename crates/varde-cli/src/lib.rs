// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The compiler driver behind the `varde` tool.

pub mod bootstrap;
pub mod json;
pub mod lsp;
pub mod package;
pub mod pkg;

use varde_syntax::{Diagnostic, Span};

/// Parses and type-checks `src`. Returns every error, in source order.
pub fn check(src: &str) -> Result<varde_syntax::File, Vec<Diagnostic>> {
    let (program, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return Err(errors);
    }
    checked(&program)?;
    Ok(program)
}

/// Type-checks a parsed program.
fn checked(program: &varde_syntax::File) -> Result<varde_types::Checked<'_>, Vec<Diagnostic>> {
    let checked = varde_types::check_program(program);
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
    Ok(checked)
}

/// Compiles Varde source text to a WebAssembly module.
pub fn compile(src: &str) -> Result<Vec<u8>, Vec<Diagnostic>> {
    Ok(varde_wasmgen::emit(&compile_module(src, true)?))
}

/// Compiles one unit of the file (an `app`, a `tjeneste` or `main`).
pub fn compile_unit(src: &str, unit: Option<&str>) -> Result<Vec<u8>, Vec<Diagnostic>> {
    Ok(varde_wasmgen::emit(&compile_module_unit(src, true, unit)?))
}

/// Compiles to the IR, with or without the optimisations.
pub fn compile_module(src: &str, optimize: bool) -> Result<varde_ir::ir::Module, Vec<Diagnostic>> {
    compile_module_unit(src, optimize, None)
}

/// `compile_module` for a named unit.
pub fn compile_module_unit(
    src: &str,
    optimize: bool,
    unit: Option<&str>,
) -> Result<varde_ir::ir::Module, Vec<Diagnostic>> {
    let (program, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut checked = checked(&program)?;
    varde_ir::lower::lower_unit(&mut checked, optimize, unit).map_err(|e| vec![e])
}
