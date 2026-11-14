// SPDX-License-Identifier: Apache-2.0
//! The compiler driver behind the `varde` tool.

use varde_syntax::Diagnostic;

/// Compiles Varde source text to a WebAssembly module.
pub fn compile(src: &str) -> Result<Vec<u8>, Vec<Diagnostic>> {
    let program = varde_syntax::parse(src).map_err(|e| vec![e])?;
    varde_types::check(&program)?;
    let module = varde_ir::lower(&program).map_err(|e| vec![e])?;
    Ok(varde_wasmgen::emit(&module))
}
