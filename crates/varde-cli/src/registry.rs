// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A register is a folder: `<register>/<name>/<version>/` holds the package's
//! files and a `SHA256` file with their checksum (V13.3, D179).
//!
//! The checksum covers `varde.pkg` and every `.varde` file, by relative path
//! in sorted order, each as `path`, its length and its bytes, so renaming,
//! adding or changing a file changes it.

use std::path::{Path, PathBuf};

use crate::manifest::{self, Manifest, Source};
use crate::message::{Message, message, plain};
use crate::semver::Version;
use crate::sha256;

/// The files of a package: relative path (with `/`) and bytes, sorted.
pub type Files = Vec<(String, Vec<u8>)>;

/// The checksum file in a register entry.
pub const CHECKSUM_FILE: &str = "SHA256";

/// Reads `varde.pkg` and every `.varde` file under `dir` (hidden folders,
/// `target` and symbolic links are skipped).
pub fn read_files(dir: &Path) -> Result<Files, Message> {
    fn walk(base: &Path, dir: &Path, out: &mut Files) -> Result<(), Message> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| plain(format!("{}: {e}", dir.display())))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for path in entries {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let kind = std::fs::symlink_metadata(&path)
                .map_err(|e| plain(format!("{}: {e}", path.display())))?
                .file_type();
            if kind.is_dir() {
                if !name.starts_with('.') && name != "target" {
                    walk(base, &path, out)?;
                }
            } else if kind.is_file()
                && (name == "varde.pkg" && path.parent() == Some(base)
                    || path.extension().is_some_and(|e| e == "varde"))
            {
                let parts = path
                    .strip_prefix(base)
                    .map_err(|e| plain(e.to_string()))?
                    .components()
                    .map(|c| c.as_os_str().to_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
                    .filter(|parts| parts.iter().all(|p| !p.contains(['\n', '\r'])));
                let Some(parts) = parts else {
                    return Err(message(
                        format!(
                            "{}: a file name that is not UTF-8 or has a line break is not allowed in a package",
                            path.display()
                        ),
                        format!(
                            "{}: et filnavn som ikke er UTF-8 eller har linjeskift er ikke tillatt i en pakke",
                            path.display()
                        ),
                    ));
                };
                let bytes =
                    std::fs::read(&path).map_err(|e| plain(format!("{}: {e}", path.display())))?;
                out.push((parts.join("/"), bytes));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

/// The checksum of a package's files, as 64 hexadecimal digits.
pub fn checksum(files: &Files) -> String {
    let mut data = Vec::new();
    for (path, bytes) in files {
        data.extend_from_slice(format!("{path}\n{}\n", bytes.len()).as_bytes());
        data.extend_from_slice(bytes);
        data.push(b'\n');
    }
    sha256::hex(&data)
}

/// A package read from a register or a folder, checked.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub files: Files,
    pub checksum: String,
}

/// Reads a package folder: its manifest and files.
pub fn load(dir: &Path) -> Result<Loaded, Message> {
    let files = read_files(dir)?;
    let Some(text) = files
        .iter()
        .find(|(p, _)| p == "varde.pkg")
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
    else {
        return Err(message(
            format!("{}: there is no varde.pkg", dir.display()),
            format!("{}: det finnes ingen varde.pkg", dir.display()),
        ));
    };
    let manifest = manifest::parse(&text).map_err(|e| {
        message(
            format!("{}/varde.pkg: {}", dir.display(), e.english_text()),
            format!("{}/varde.pkg: {}", dir.display(), e.norwegian_text()),
        )
    })?;
    let checksum = checksum(&files);
    Ok(Loaded {
        dir: dir.to_path_buf(),
        manifest,
        files,
        checksum,
    })
}

fn entry(register: &Path, name: &str, version: Version) -> PathBuf {
    register.join(name).join(version.to_string())
}

/// What `publish` did.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub name: String,
    pub version: Version,
    pub checksum: String,
}

/// Copies the package in `dir` into `register`. A version is never replaced,
/// and a published package may not depend on a folder on someone's disk.
pub fn publish(register: &Path, dir: &Path) -> Result<Published, Message> {
    let package = load(dir)?;
    let m = &package.manifest;
    if !package.files.iter().any(|(p, _)| p.ends_with(".varde")) {
        return Err(message(
            format!("{}: the package has no .varde files", dir.display()),
            format!("{}: pakken har ingen .varde-filer", dir.display()),
        ));
    }
    if let Some(d) = m
        .dependencies
        .iter()
        .find(|d| matches!(d.source, Source::Path(_)))
    {
        return Err(message(
            format!(
                "'{}' depends on '{}' by path; a published package may only depend on packages in a register",
                m.name, d.name
            ),
            format!(
                "'{}' avhenger av '{}' med sti; en publisert pakke kan bare avhenge av pakker i et register",
                m.name, d.name
            ),
        ));
    }
    // A register inside the package would be copied into the package.
    let resolved = resolve_existing;
    if let (Ok(reg), Ok(pkg)) = (resolved(register), resolved(dir))
        && reg.starts_with(&pkg)
    {
        return Err(message(
            format!(
                "the register {} is inside the package {}; publish from another folder or use a register outside it",
                register.display(),
                dir.display()
            ),
            format!(
                "registeret {} ligger inne i pakken {}; publiser fra en annen mappe eller bruk et register utenfor",
                register.display(),
                dir.display()
            ),
        ));
    }
    let target = entry(register, &m.name, m.version);
    if target.exists() {
        return Err(message(
            format!(
                "{} {} is already in the register; a version is never replaced",
                m.name, m.version
            ),
            format!(
                "{} {} finnes allerede i registeret; en versjon erstattes aldri",
                m.name, m.version
            ),
        ));
    }
    // Written beside the target and moved into place, so a failed copy never
    // leaves a half package that looks real.
    let temp = register.join(&m.name).join(format!(".new-{}", m.version));
    let _ = std::fs::remove_dir_all(&temp);
    for (rel, bytes) in &package.files {
        let path = temp.join(rel);
        std::fs::create_dir_all(path.parent().unwrap_or(&temp))
            .map_err(|e| plain(format!("{}: {e}", path.display())))?;
        std::fs::write(&path, bytes).map_err(|e| plain(format!("{}: {e}", path.display())))?;
    }
    std::fs::write(temp.join(CHECKSUM_FILE), format!("{}\n", package.checksum))
        .map_err(|e| plain(format!("{}: {e}", temp.display())))?;
    std::fs::rename(&temp, &target).map_err(|e| plain(format!("{}: {e}", target.display())))?;
    Ok(Published {
        name: m.name.clone(),
        version: m.version,
        checksum: package.checksum,
    })
}

/// The path with every link resolved as far as it exists; the part that does
/// not exist yet is appended as written.
fn resolve_existing(path: &Path) -> std::io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut head = absolute.as_path();
    loop {
        if let Ok(real) = head.canonicalize() {
            let mut out = real;
            out.extend(rest.iter().rev());
            return Ok(out);
        }
        match (head.file_name(), head.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_owned());
                head = parent;
            }
            _ => return Ok(absolute),
        }
    }
}

/// A folder that is a folder itself, not a link to one.
fn real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

/// The versions of `name` in the register, sorted (none when the name is
/// unknown). A register folder that does not exist is an error, so that a
/// misspelt path is not taken for an empty register.
pub fn versions(register: &Path, name: &str) -> Result<Vec<Version>, Message> {
    if !register.is_dir() {
        return Err(message(
            format!("the register folder {} does not exist", register.display()),
            format!("registermappen {} finnes ikke", register.display()),
        ));
    }
    // Only valid names are looked up, so a name can never leave the register.
    if !manifest::valid_name(name) {
        return Ok(Vec::new());
    }
    let Ok(read) = std::fs::read_dir(register.join(name)) else {
        return Ok(Vec::new());
    };
    let mut found: Vec<Version> = read
        .filter_map(|e| e.ok())
        .filter(|e| real_dir(&e.path()))
        .filter_map(|e| Version::parse(&e.file_name().to_string_lossy()).ok())
        .collect();
    found.sort();
    Ok(found)
}

/// Reads one version from the register and checks it against its `SHA256`
/// file and against its own manifest. A register package may not depend on
/// a folder by path.
pub fn fetch(register: &Path, name: &str, version: Version) -> Result<Loaded, Message> {
    let dir = entry(register, name, version);
    if !manifest::valid_name(name) || !real_dir(&dir) {
        return Err(message(
            format!("{name} {version} is not in the register"),
            format!("{name} {version} finnes ikke i registeret"),
        ));
    }
    let package = load(&dir)?;
    let recorded = std::fs::read_to_string(dir.join(CHECKSUM_FILE))
        .map_err(|e| plain(format!("{}: {e}", dir.join(CHECKSUM_FILE).display())))?;
    if recorded.trim() != package.checksum {
        return Err(message(
            format!(
                "{name} {version} in the register does not match its checksum (recorded {}, found {})",
                recorded.trim(),
                package.checksum
            ),
            format!(
                "{name} {version} i registeret stemmer ikke med sjekksummen (oppgitt {}, funnet {})",
                recorded.trim(),
                package.checksum
            ),
        ));
    }
    if package.manifest.name != name || package.manifest.version != version {
        return Err(message(
            format!(
                "{name} {version} in the register holds {} {}",
                package.manifest.name, package.manifest.version
            ),
            format!(
                "{name} {version} i registeret inneholder {} {}",
                package.manifest.name, package.manifest.version
            ),
        ));
    }
    if let Some(d) = package
        .manifest
        .dependencies
        .iter()
        .find(|d| matches!(d.source, Source::Path(_)))
    {
        return Err(message(
            format!(
                "{name} {version} in the register depends on '{}' by path, which a register package may not",
                d.name
            ),
            format!(
                "{name} {version} i registeret avhenger av '{}' med sti, noe en registerpakke ikke kan",
                d.name
            ),
        ));
    }
    Ok(package)
}
