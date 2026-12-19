// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Builds a package with its dependencies (V13.6–V13.7, D179).
//!
//! `install` finds the packages and keeps the lock file; `compile` puts their
//! sources together, dependencies first, and compiles them as one module.
//!
//! Rules that keep a dependency from asking for more than the program that
//! uses it: a dependency may not declare an `app`, a service or a compiler
//! unit. Handles (`uses`) exist only in apps and services (spec §3.4), so a
//! dependency cannot ask for one; only the root package gets rights. Two
//! packages may not declare the same top-level name.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use varde_syntax::{ItemKind, Lang};

use crate::lockfile::{self, Lock};
use crate::message::{Message, message, plain};
use crate::package::{self, PackageSource};
use crate::registry;
use crate::resolve::{self, Origin, Resolution};

/// What a command may do with the lock file.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub register: Option<PathBuf>,
    /// Fail instead of writing a changed lock file.
    pub locked: bool,
    /// Never write the lock file (`tree` only looks).
    pub dry: bool,
    /// `Some(names)`: let these move to newer versions (empty: all of them).
    pub update: Option<Vec<String>>,
}

impl Options {
    /// The register from `--register` or, failing that, `VARDE_REGISTER`.
    pub fn with_register(mut self, given: Option<&str>) -> Options {
        self.register = given
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("VARDE_REGISTER").map(PathBuf::from));
        self
    }
}

/// True when `dir` holds a `varde.pkg`.
pub fn has_manifest(dir: &Path) -> bool {
    dir.join("varde.pkg").is_file()
}

/// Resolves the packages of `root` and brings its lock file up to date.
pub fn install(root: &Path, options: &Options) -> Result<(Resolution, Lock), Message> {
    let lock_path = root.join(lockfile::FILE);
    let existing = match std::fs::read_to_string(&lock_path) {
        Ok(text) => Some(Lock::parse(&text)?),
        Err(_) => None,
    };
    let known = existing.clone().unwrap_or_default();
    let keep = match &options.update {
        None => known.clone(),
        Some(names) if names.is_empty() => Lock::default(),
        Some(names) => {
            if let Some(unknown) = names
                .iter()
                .find(|n| !known.entries.iter().any(|e| &e.name == *n))
            {
                return Err(Message {
                    english: format!(
                        "'{unknown}' is not in {}; nothing to update",
                        lockfile::FILE
                    ),
                    norwegian: format!(
                        "'{unknown}' står ikke i {}; ingenting å oppdatere",
                        lockfile::FILE
                    ),
                });
            }
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            known.without(&names)
        }
    };
    let resolution = resolve::resolve(root, options.register.as_deref(), &keep.preferred())?;
    // A package whose files changed under the same version is never accepted
    // silently, unless the person asked for it with `update`.
    keep.check_unchanged(&resolution)?;
    let lock = Lock::of(&resolution);
    if options.locked {
        match &existing {
            // A package without dependencies has no lock file to demand.
            None if lock.entries.is_empty() => {}
            None => {
                return Err(Message {
                    english: format!("there is no {}; run `varde install` first", lockfile::FILE),
                    norwegian: format!(
                        "det finnes ingen {}; kjør `varde install` først",
                        lockfile::FILE
                    ),
                });
            }
            Some(existing) => existing.check_matches(&resolution)?,
        }
    } else if !options.dry && existing.as_ref() != Some(&lock) {
        if lock.entries.is_empty() && existing.is_none() {
            // Nothing to lock; no file is written for a package without dependencies.
        } else {
            std::fs::write(&lock_path, lock.write())
                .map_err(|e| plain(format!("{}: {e}", lock_path.display())))?;
        }
    }
    Ok((resolution, lock))
}

/// The sources of a resolved build as one package source, after the checks
/// on what a dependency may contain.
pub fn assemble(resolution: &Resolution, lang: Lang) -> Result<PackageSource, Vec<String>> {
    // The modules each package offers to the ones that depend on it.
    let mut modules: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for p in &resolution.packages {
        let names = p
            .package
            .files
            .iter()
            .filter_map(|(path, _)| path.strip_suffix(".varde"))
            .filter_map(|path| path.rsplit('/').next())
            .map(str::to_string)
            .collect();
        modules.insert(p.name.clone(), names);
    }
    let mut combined: Option<PackageSource> = None;
    let mut declared: BTreeMap<String, String> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    for p in &resolution.packages {
        let externals: BTreeMap<String, BTreeSet<String>> = p
            .dependencies
            .iter()
            .map(|d| (d.clone(), modules.get(d).cloned().unwrap_or_default()))
            .collect();
        let source =
            package::load_named(&p.package.dir, &p.name, &externals).map_err(|e| vec![e])?;
        let root = p.origin == Origin::Root;
        for file in &source.files {
            let text = std::fs::read_to_string(file)
                .map_err(|e| vec![format!("{}: {e}", file.display())])?;
            let (ast, _) = varde_syntax::parse_all(&text);
            for item in &ast.items {
                let (kind, name) = match &item.kind {
                    ItemKind::Fn(f) => ("fn", f.name.name.clone()),
                    ItemKind::Type(t) => ("type", t.name.name.clone()),
                    ItemKind::Protocol(t) => ("protocol", t.name.name.clone()),
                    ItemKind::Const(c) => ("const", c.name.name.clone()),
                    ItemKind::Component(u) => ("component", u.name.name.clone()),
                    ItemKind::App(u) => ("app", u.name.name.clone()),
                    ItemKind::Service(u) => ("service", u.name.name.clone()),
                    ItemKind::Compiler(u) => ("compiler", u.name.name.clone()),
                    ItemKind::Extend(_) => continue,
                };
                if !root && matches!(kind, "app" | "service" | "compiler") {
                    problems.push(
                        message(
                            format!(
                                "{}: the dependency '{}' declares the {kind} '{name}'; only the root package may (it would get rights the program did not ask for)",
                                file.display(),
                                p.name
                            ),
                            format!(
                                "{}: avhengigheten '{}' deklarerer {kind} '{name}'; bare rotpakken kan det (ellers fikk den rettigheter programmet ikke ba om)",
                                file.display(),
                                p.name
                            ),
                        )
                        .text(lang),
                    );
                }
                if let Some(first) = declared.get(&name) {
                    if *first != p.name {
                        problems.push(
                            message(
                                format!(
                                    "'{name}' is declared in both '{first}' and '{}' (all packages share one namespace)",
                                    p.name
                                ),
                                format!(
                                    "'{name}' er deklarert i både '{first}' og '{}' (alle pakker deler ett navnerom)",
                                    p.name
                                ),
                            )
                            .text(lang),
                        );
                    }
                } else {
                    declared.insert(name, p.name.clone());
                }
            }
        }
        match &mut combined {
            None => combined = Some(source),
            Some(all) => all.append(source),
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    combined.ok_or_else(|| vec!["there are no packages".to_string()])
}

/// Compiles `root` with its dependencies to one module.
pub fn compile(
    root: &Path,
    unit: Option<&str>,
    options: &Options,
    lang: Lang,
) -> Result<Vec<u8>, Vec<String>> {
    let (resolution, _) = install(root, options).map_err(|m| vec![m.text(lang)])?;
    let source = assemble(&resolution, lang)?;
    crate::compile_unit(&source.source, unit)
        .map_err(|errors| errors.iter().map(|d| source.render(d)).collect())
}

/// `name version (where from)` per package, dependencies first, for `tree`.
pub fn describe(resolution: &Resolution) -> Vec<String> {
    resolution
        .packages
        .iter()
        .map(|p| {
            let from = match &p.origin {
                Origin::Root => "root".to_string(),
                Origin::Register => "register".to_string(),
                Origin::Path(path) => format!("path {}", path.display()),
            };
            format!("{} {} ({from})", p.name, p.version)
        })
        .collect()
}

/// What `add` puts into the manifest.
#[derive(Debug, Clone, PartialEq)]
pub enum Add {
    /// A requirement, or the newest version in the register when none is given.
    Requirement(Option<String>),
    /// A folder.
    Path(String),
}

/// `varde add`: puts a dependency into `varde.pkg`, resolves, and keeps the
/// manifest as it was when that fails. The text of the file is edited, so
/// comments stay.
pub fn add(root: &Path, name: &str, what: &Add, options: &Options) -> Result<String, Message> {
    let path = root.join("varde.pkg");
    let old =
        std::fs::read_to_string(&path).map_err(|e| plain(format!("{}: {e}", path.display())))?;
    let manifest = crate::manifest::parse(&old).map_err(|e| Message {
        english: e.text(Lang::English),
        norwegian: e.text(Lang::Norwegian),
    })?;
    if !crate::manifest::valid_name(name) {
        return Err(Message {
            english: format!("'{name}' is not a package name"),
            norwegian: format!("'{name}' er ikke et pakkenavn"),
        });
    }
    if manifest.dependencies.iter().any(|d| d.name == name) {
        return Err(Message {
            english: format!("'{name}' is already a dependency"),
            norwegian: format!("'{name}' er allerede en avhengighet"),
        });
    }
    let value = match what {
        Add::Path(dir) => format!("{{ sti = \"{dir}\" }}"),
        Add::Requirement(Some(req)) => format!("\"{req}\""),
        Add::Requirement(None) => {
            let Some(register) = options.register.as_deref() else {
                return Err(Message {
                    english: "no register: give one with --register or VARDE_REGISTER, or a requirement".into(),
                    norwegian: "ingen register: oppgi ett med --register eller VARDE_REGISTER, eller et krav".into(),
                });
            };
            let all = registry::versions(register, name)?;
            let Some(best) = all.last() else {
                return Err(Message {
                    english: format!("the package '{name}' is not in the register"),
                    norwegian: format!("pakken '{name}' finnes ikke i registeret"),
                });
            };
            format!("\"^{}.{}.{}\"", best.major, best.minor, best.patch)
        }
    };
    let line = format!("{name} = {value}");
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    let header = lines
        .iter()
        .position(|l| matches!(l.trim(), "[avhengigheter]" | "[dependencies]"));
    match header {
        Some(at) => lines.insert(at + 1, line.clone()),
        None => {
            lines.push(String::new());
            lines.push("[avhengigheter]".into());
            lines.push(line.clone());
        }
    }
    let mut new = lines.join("\n");
    new.push('\n');
    crate::manifest::parse(&new).map_err(|e| Message {
        english: e.text(Lang::English),
        norwegian: e.text(Lang::Norwegian),
    })?;
    std::fs::write(&path, &new).map_err(|e| plain(format!("{}: {e}", path.display())))?;
    if let Err(e) = install(root, options) {
        let _ = std::fs::write(&path, old);
        return Err(e);
    }
    Ok(line)
}

/// `varde tree`: the packages with what each one depends on.
pub fn tree(resolution: &Resolution) -> String {
    let mut out = String::new();
    for p in resolution.packages.iter().rev() {
        let from = match &p.origin {
            Origin::Root => String::new(),
            Origin::Register => " [register]".to_string(),
            Origin::Path(path) => format!(" [sti {}]", path.display()),
        };
        out.push_str(&format!("{} {}{from}\n", p.name, p.version));
        for d in &p.dependencies {
            let version = resolution
                .packages
                .iter()
                .find(|q| q.name == *d)
                .map(|q| q.version.to_string())
                .unwrap_or_default();
            out.push_str(&format!("  {d} {version}\n"));
        }
    }
    out
}
