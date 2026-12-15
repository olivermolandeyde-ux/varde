// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The compiler driver behind the `varde` tool.

pub mod bootstrap;
pub mod dap;
pub mod debug;
pub mod debuginfo;
pub mod deps;
pub mod json;
pub mod lockfile;
pub mod lsp;
pub mod manifest;
pub mod message;
pub mod package;
pub mod pkg;
pub mod profile;
pub mod registry;
pub mod resolve;
pub mod semver;
pub mod sha256;

use varde_syntax::{Diagnostic, Span};

/// Parses and type-checks a program, nothing more (the Varde compiler's
/// checker is compared with this one).
pub fn check_types(src: &str) -> Result<varde_syntax::File, Vec<Diagnostic>> {
    let (program, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return Err(errors);
    }
    checked(&program)?;
    Ok(program)
}

/// Parses and type-checks `src`. Returns every error, in source order.
pub fn check(src: &str) -> Result<varde_syntax::File, Vec<Diagnostic>> {
    let (program, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut checked = checked(&program)?;
    // The errors of `comptime` code come from running it, which happens when
    // the program is lowered (D167). Only those count here; any other
    // lowering failure is left to a build. A program without `comptime` is
    // not lowered at all.
    if src.contains("comptime")
        && let Err(e) = varde_ir::lower::lower_unit(&mut checked, false, None)
        && varde_ir::lower::is_comptime_error(&e.message)
    {
        return Err(vec![e]);
    }
    drop(checked);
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

/// `compile_unit` with the `varde.debug` section (V12.6), without the
/// optimiser.
pub fn compile_debug(src: &str, unit: Option<&str>) -> Result<Vec<u8>, Vec<Diagnostic>> {
    // Not optimised: an inlined function would have no frame to stop in.
    let module = compile_module_unit(src, false, unit)?;
    Ok(varde_wasmgen::emit_debug(
        &module,
        &[(varde_types::USER, src)],
    ))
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

/// The `.varde` files named by `paths`: a file stands for itself, a folder
/// for every `.varde` file below it, in name order. Hidden folders and
/// `target` are skipped. A path that does not exist is an error (V12.11).
pub fn expand_sources(paths: &[&str]) -> Result<Vec<String>, String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) -> Result<(), String> {
        let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for path in entries {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if path.is_dir() {
                if !name.starts_with('.') && name != "target" {
                    walk(&path, out)?;
                }
            } else if path.extension().is_some_and(|e| e == "varde") {
                out.push(path.to_string_lossy().to_string());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for path in paths {
        let p = std::path::Path::new(path);
        if p.is_dir() {
            walk(p, &mut out)?;
        } else if p.exists() {
            out.push((*path).to_string());
        } else {
            return Err(format!("{path}: no such file or folder"));
        }
    }
    Ok(out)
}
