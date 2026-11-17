// SPDX-License-Identifier: Apache-2.0
//! V10.1: the first multi-file package foundation.
//!
//! A package is a directory of `.varde` files. Files are discovered in a
//! deterministic sorted order, same-package imports form a checked
//! dependency graph, and the sources are compiled together so declarations
//! can be used across files. This is deliberately a small foundation:
//! same-package modules share one namespace, and imports from other
//! packages are rejected instead of being silently ignored.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use varde_syntax::Diagnostic;

/// One source file in the package and where its text starts in `source`.
struct Part {
    path: PathBuf,
    start: usize,
}

/// A discovered package, ready to compile.
pub struct PackageSource {
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
    pub source: String,
    parts: Vec<Part>,
}

/// Finds and reads every `.varde` file under `root`, checks the imports and
/// returns one source string. The path order is sorted, so the result does
/// not depend on filesystem enumeration order.
pub fn load(root: &Path) -> Result<PackageSource, String> {
    let mut paths = Vec::new();
    collect(root, &mut paths)?;
    paths.sort();
    if paths.is_empty() {
        return Err(format!(
            "{}: the package contains no .varde files",
            root.display()
        ));
    }

    let package_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("package")
        .to_string();
    let mut modules: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
    for path in &paths {
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("{}: the file name is not UTF-8", path.display()))?
            .to_string();
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (ast, errors) = varde_syntax::parse_all(&text);
        if let Some(d) = errors.first() {
            let (line, col) = line_col(&text, d.span.start);
            return Err(format!("{}:{line}:{col}: {}", path.display(), d.message));
        }
        if modules.insert(name.clone(), (path.clone(), text)).is_some() {
            return Err(format!(
                "{}: two files are both module '{name}'",
                path.display()
            ));
        }
        for import in &ast.imports {
            let parts: Vec<&str> = import.path.iter().map(|i| i.name.as_str()).collect();
            let dep = match parts.as_slice() {
                ["tindr", ..] | ["varde", ..] => continue,
                [module] => *module,
                [first, module] if *first == package_name => *module,
                _ => {
                    return Err(format!(
                        "{}: external package import '{}' is not supported by the V10.1 package foundation",
                        path.display(),
                        parts.join(".")
                    ));
                }
            };
            if !modules.contains_key(dep)
                && !paths
                    .iter()
                    .any(|p| p.file_stem().and_then(|n| n.to_str()) == Some(dep))
            {
                return Err(format!(
                    "{}: imported module '{dep}' was not found",
                    path.display()
                ));
            }
        }
    }

    // Build the graph after every module name is known, so declaration order
    // inside the directory cannot matter.
    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, (path, text)) in &modules {
        let (ast, _) = varde_syntax::parse_all(text);
        let mut edges = Vec::new();
        for import in &ast.imports {
            let parts: Vec<&str> = import.path.iter().map(|i| i.name.as_str()).collect();
            let dep = match parts.as_slice() {
                ["tindr", ..] | ["varde", ..] => continue,
                [module] => *module,
                [first, module] if *first == package_name => *module,
                _ => continue,
            };
            if !modules.contains_key(dep) {
                return Err(format!(
                    "{}: imported module '{dep}' was not found",
                    path.display()
                ));
            }
            edges.push(dep.to_string());
        }
        edges.sort();
        edges.dedup();
        graph.insert(name.clone(), edges);
    }
    check_cycles(&graph)?;

    let mut source = String::new();
    let mut parts = Vec::new();
    let mut files = Vec::new();
    for (name, (path, text)) in &modules {
        let _ = name;
        let start = source.len();
        let stripped = strip_imports(text);
        source.push_str(&stripped);
        if !source.ends_with('\n') {
            source.push('\n');
        }
        parts.push(Part {
            path: path.clone(),
            start,
        });
        files.push(path.clone());
    }
    Ok(PackageSource {
        root: root.to_path_buf(),
        files,
        source,
        parts,
    })
}

/// Compiles a package to one module. `unit` selects an app, service,
/// compiler or `main` declaration, as with a single file.
pub fn compile(root: &Path, unit: Option<&str>) -> Result<Vec<u8>, Vec<String>> {
    let package = load(root).map_err(|e| vec![e])?;
    crate::compile_unit(&package.source, unit)
        .map_err(|errors| errors.iter().map(|d| package.render(d)).collect())
}

impl PackageSource {
    /// Formats a diagnostic against the file and line it came from.
    fn render(&self, d: &Diagnostic) -> String {
        let at = d.span.start.min(self.source.len());
        let part = self
            .parts
            .iter()
            .rev()
            .find(|p| p.start <= at)
            .or_else(|| self.parts.first());
        let Some(part) = part else {
            return d.message.clone();
        };
        let (line, col) = line_col(&self.source[part.start..], at - part.start);
        format!("{}:{line}:{col}: {}", part.path.display(), d.message)
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    entries.sort();
    for path in entries {
        let ty = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .file_type();
        if ty.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name != "target" && !name.starts_with('.') {
                collect(&path, out)?;
            }
        } else if ty.is_file() && path.extension().is_some_and(|e| e == "varde") {
            out.push(path);
        }
    }
    Ok(())
}

/// Imports are declarations for the graph, not code. Blank their lines and
/// keep the newlines so line/column positions stay intact.
fn strip_imports(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.split_inclusive('\n') {
        if line.trim_start().starts_with("import ") {
            out.push_str(&" ".repeat(line.trim_end_matches(['\r', '\n']).len()));
            if line.ends_with('\n') {
                out.push('\n');
            }
        } else {
            out.push_str(line);
        }
    }
    out
}

fn check_cycles(graph: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    fn visit(
        name: &str,
        graph: &BTreeMap<String, Vec<String>>,
        state: &mut BTreeMap<String, u8>,
        stack: &mut Vec<String>,
    ) -> Result<(), String> {
        match state.get(name).copied().unwrap_or(0) {
            1 => {
                let at = stack.iter().position(|n| n == name).unwrap_or(0);
                let mut cycle = stack[at..].to_vec();
                cycle.push(name.to_string());
                return Err(format!("cyclic package imports: {}", cycle.join(" -> ")));
            }
            2 => return Ok(()),
            _ => {}
        }
        state.insert(name.to_string(), 1);
        stack.push(name.to_string());
        if let Some(edges) = graph.get(name) {
            for next in edges {
                visit(next, graph, state, stack)?;
            }
        }
        stack.pop();
        state.insert(name.to_string(), 2);
        Ok(())
    }
    let mut state = BTreeMap::new();
    let mut stack = Vec::new();
    for name in graph.keys() {
        visit(name, graph, &mut state, &mut stack)?;
    }
    Ok(())
}

fn line_col(src: &str, at: usize) -> (usize, usize) {
    let before = &src[..at.min(src.len())];
    let line = before.bytes().filter(|b| *b == b'\n').count() + 1;
    let col = before
        .rsplit_once('\n')
        .map_or(before.len(), |(_, tail)| tail.len())
        + 1;
    (line, col)
}
