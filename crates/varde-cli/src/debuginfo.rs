// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Reads the `varde.debug` section that `varde build --debug` writes
//! (V12.6): which WebAssembly function is which Varde function, and where
//! it is declared.

/// One Varde function of a debug build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebugEntry {
    /// The WebAssembly function index (imports first).
    pub index: u32,
    pub name: String,
    /// The file number the build was given (1 for a single file).
    pub file: usize,
    /// 1-based line and column of the declaration.
    pub line: usize,
    pub column: usize,
    pub params: Vec<String>,
}

/// The entries of a module, or `None` when it has no debug section.
pub fn read(wasm: &[u8]) -> Option<Vec<DebugEntry>> {
    let module = varde_wasm::decode::decode(wasm).ok()?;
    let section = module.custom.iter().find(|c| c.name == "varde.debug")?;
    let text = std::str::from_utf8(section.data).ok()?;
    let mut lines = text.lines();
    if lines.next()? != "varde.debug 1" {
        return None;
    }
    let mut out = Vec::new();
    for line in lines {
        let mut f = line.split('\t');
        if f.next()? != "func" {
            continue;
        }
        let index = f.next()?.parse().ok()?;
        let name = f.next()?.to_string();
        let file = f.next()?.parse().ok()?;
        let line = f.next()?.parse().ok()?;
        let column = f.next()?.parse().ok()?;
        let params = f
            .next()
            .unwrap_or("")
            .split(',')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        out.push(DebugEntry {
            index,
            name,
            file,
            line,
            column,
            params,
        });
    }
    Some(out)
}
