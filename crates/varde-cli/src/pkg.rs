// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `.tindrapp` packages: the manifest built from `uses` lines, the container
//! and the lock file (V8, D63).

use std::path::Path;

use varde_syntax::{File, ItemKind, MemberKind, TypeExpr, UnitDecl};

use crate::json::Json;

/// First bytes of every package.
pub const MAGIC: &[u8; 8] = b"VARDEPKG";
/// Container format version, after the magic.
pub const FORMAT: u8 = 1;

/// A built package: the manifest text, the lock file and the container.
pub struct Package {
    pub manifest: String,
    pub lock: String,
    pub bytes: Vec<u8>,
}

/// Builds the manifest, the container and the lock text for one unit.
pub fn assemble(src: &str, path: &str, wasm: &[u8], unit: Option<&str>) -> Result<Package, String> {
    let (file, errors) = varde_syntax::parse_all(src);
    if let Some(first) = errors.first() {
        return Err(format!("the file has syntax errors: {}", first.message));
    }
    let (kind, declaration) = find_unit(&file, unit)?;
    // A log handle is always number 1; an app also gets the window as 2.
    let first_handle = if kind == "app" { 3 } else { 2 };
    let mut uses = Vec::new();
    let mut restart = None;
    for member in &declaration.members {
        match &member.kind {
            MemberKind::Uses(name, ty) => uses.push((name.name.clone(), handle_type(ty))),
            MemberKind::Restart(expr) => {
                restart = Some(src[expr.span.start..expr.span.end].trim().to_string());
            }
            _ => {}
        }
    }
    let manifest = Json::Obj(vec![
        ("format".into(), Json::from(FORMAT as i64)),
        ("contract".into(), Json::from(varde_rt::CONTRACT_VERSION)),
        ("name".into(), Json::from(declaration.name.name.as_str())),
        ("kind".into(), Json::from(kind)),
        ("window".into(), Json::Bool(kind == "app")),
        ("log".into(), Json::Bool(true)),
        (
            "uses".into(),
            Json::Arr(
                uses.iter()
                    .enumerate()
                    .map(|(i, (name, ty))| {
                        Json::Obj(vec![
                            ("name".into(), Json::from(name.as_str())),
                            ("type".into(), Json::from(ty.as_str())),
                            ("handle".into(), Json::from((first_handle + i) as i64)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "restart".into(),
            match restart.as_deref() {
                Some(text) => Json::from(text),
                None => Json::Null,
            },
        ),
        (
            "module".into(),
            Json::from(format!("{}.wasm", declaration.name.name)),
        ),
    ])
    .write();
    Ok(Package {
        bytes: pack(&manifest, wasm),
        lock: lock_text(path, src, wasm, &manifest),
        manifest,
    })
}

fn find_unit<'a>(
    file: &'a File,
    wanted: Option<&str>,
) -> Result<(&'static str, &'a UnitDecl), String> {
    let units: Vec<(&'static str, &UnitDecl)> = file
        .items
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::App(unit) => Some(("app", unit)),
            ItemKind::Service(unit) => Some(("service", unit)),
            _ => None,
        })
        .collect();
    if let Some(name) = wanted {
        return units
            .iter()
            .find(|(_, unit)| unit.name.name == name)
            .map(|(kind, unit)| (*kind, *unit))
            .ok_or_else(|| format!("no app or service named '{name}'"));
    }
    match units.len() {
        0 => Err("the file declares no app or service".into()),
        1 => Ok(units[0]),
        _ => Err("the file declares more than one unit; use --unit NAME".into()),
    }
}

fn handle_type(ty: &varde_syntax::Type) -> String {
    match &ty.kind {
        TypeExpr::Named { path, .. } => path
            .last()
            .map(|ident| ident.name.clone())
            .unwrap_or_default(),
        // The checker rejects anything else in a `uses` line.
        _ => String::new(),
    }
}

fn pack(manifest: &str, wasm: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(MAGIC.len() + 5 + manifest.len() + wasm.len());
    out.extend_from_slice(MAGIC);
    out.push(FORMAT);
    out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    out.extend_from_slice(manifest.as_bytes());
    out.extend_from_slice(wasm);
    out
}

/// Reads a package back: the manifest text and the module.
pub fn unpack(bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    let header = MAGIC.len() + 5;
    if bytes.len() < header || !bytes.starts_with(MAGIC) {
        return Err("not a .tindrapp package".into());
    }
    let format = bytes[MAGIC.len()];
    if format != FORMAT {
        return Err(format!("unknown package format {format}"));
    }
    let length = u32::from_le_bytes([
        bytes[MAGIC.len() + 1],
        bytes[MAGIC.len() + 2],
        bytes[MAGIC.len() + 3],
        bytes[MAGIC.len() + 4],
    ]) as usize;
    let start = header;
    let end = start
        .checked_add(length)
        .ok_or("the manifest length overflows")?;
    let manifest = bytes.get(start..end).ok_or("the manifest is cut short")?;
    let manifest = String::from_utf8(manifest.to_vec())
        .map_err(|_| "the manifest is not UTF-8".to_string())?;
    let module = bytes[end..].to_vec();
    // A package holds one module; a container without one is broken even if
    // its header and manifest look right.
    if !module.starts_with(b"\0asm") {
        return Err("the package holds no WebAssembly module".into());
    }
    Ok((manifest, module))
}

/// Checks an existing `varde.lock` against a freshly built package.
///
/// The lock text is deterministic and contains a fingerprint of the source,
/// the manifest and the module, so an exact comparison says everything the
/// fingerprints would, without parsing them again.
pub fn check_lock(lock: &str, fresh: &Package) -> Result<(), String> {
    if lock.trim_end() == fresh.lock.trim_end() {
        Ok(())
    } else {
        Err("varde.lock is out of date; run `varde pkg` again".into())
    }
}

/// FNV-1a 64. A cheap fingerprint, not a cryptographic hash.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn lock_text(path: &str, src: &str, wasm: &[u8], manifest: &str) -> String {
    let source = Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    format!(
        "# Generated by `varde pkg`; do not edit.\n\
         contract = \"{}\"\n\
         source = {:?}\n\
         source_fingerprint = \"fnv1a64:{:016x}\"\n\
         manifest_fingerprint = \"fnv1a64:{:016x}\"\n\
         wasm_fingerprint = \"fnv1a64:{:016x}\"\n",
        varde_rt::CONTRACT_VERSION,
        source,
        fingerprint(src.as_bytes()),
        fingerprint(manifest.as_bytes()),
        fingerprint(wasm),
    )
}
