// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Finds which packages a build uses (V13.4, D179).
//!
//! Every package in a build shares one namespace, so a name has exactly one
//! version: the highest one that satisfies every requirement on it. If none
//! does, that is an error that says who asked for what; there is no search for
//! another combination. The result is the same on every run: names are visited
//! in sorted order and the packages come out dependencies first.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::manifest::Source;
use crate::registry::{self, Loaded};
use crate::semver::{Requirement, Version};
use varde_syntax::Lang;

#[derive(Debug, Clone, PartialEq)]
pub struct ResolveError {
    pub english: String,
    pub norwegian: String,
}

impl ResolveError {
    pub fn text(&self, lang: Lang) -> String {
        match lang {
            Lang::English => self.english.clone(),
            Lang::Norwegian => self.norwegian.clone(),
        }
    }
}

fn error(english: impl Into<String>, norwegian: impl Into<String>) -> ResolveError {
    ResolveError {
        english: english.into(),
        norwegian: norwegian.into(),
    }
}

/// Where a package in the build came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Root,
    Register,
    Path(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub version: Version,
    pub origin: Origin,
    pub checksum: String,
    /// The names it depends on, sorted.
    pub dependencies: Vec<String>,
    pub package: Loaded,
}

/// The packages of a build, dependencies first and the root last.
#[derive(Debug, Clone)]
pub struct Resolution {
    pub packages: Vec<Resolved>,
}

/// Resolves the package in `root`. `register` is needed when any package asks
/// for a version; `prefer` names versions to keep when they still fit (the
/// lock file), so that a build does not move to a newer version by itself.
pub fn resolve(
    root: &Path,
    register: Option<&Path>,
    prefer: &BTreeMap<String, Version>,
) -> Result<Resolution, ResolveError> {
    let root_package = registry::load(root).map_err(|e| error(e.clone(), e))?;
    let mut choice: BTreeMap<String, Version> = BTreeMap::new();
    for _round in 0..64 {
        let graph = Graph::build(&root_package, register, &choice)?;
        let mut changed = false;
        for (name, asks) in &graph.requirements {
            let all: Vec<Version> = registry::versions(register.expect("checked in build"), name)
                .map_err(|e| error(e.clone(), e))?;
            let fits = |v: &Version| asks.iter().all(|(_, r)| r.matches(*v));
            let kept = prefer.get(name).filter(|v| all.contains(v) && fits(v));
            let best = kept
                .copied()
                .or_else(|| all.iter().copied().filter(fits).max());
            let Some(best) = best else {
                return Err(no_fit(name, asks, &all));
            };
            if choice.get(name) != Some(&best) {
                choice.insert(name.clone(), best);
                changed = true;
            }
        }
        if !changed {
            return graph.finish(root_package);
        }
    }
    Err(error(
        "the requirements keep changing the chosen versions",
        "kravene endrer stadig de valgte versjonene",
    ))
}

fn no_fit(name: &str, asks: &[(String, Requirement)], available: &[Version]) -> ResolveError {
    let who: Vec<String> = asks
        .iter()
        .map(|(by, r)| format!("{by} wants {r}"))
        .collect();
    let who_no: Vec<String> = asks
        .iter()
        .map(|(by, r)| format!("{by} vil ha {r}"))
        .collect();
    if available.is_empty() {
        return error(
            format!(
                "the package '{name}' is not in the register ({})",
                who.join(", ")
            ),
            format!(
                "pakken '{name}' finnes ikke i registeret ({})",
                who_no.join(", ")
            ),
        );
    }
    let have: Vec<String> = available.iter().map(|v| v.to_string()).collect();
    error(
        format!(
            "no version of '{name}' satisfies every requirement: {} (the register has {})",
            who.join(", "),
            have.join(", ")
        ),
        format!(
            "ingen versjon av '{name}' oppfyller alle krav: {} (registeret har {})",
            who_no.join(", "),
            have.join(", ")
        ),
    )
}

/// The packages reachable from the root with the current choices.
#[derive(Default)]
struct Graph {
    /// For each name asked for in a register: who asks, and what.
    requirements: BTreeMap<String, Vec<(String, Requirement)>>,
    packages: BTreeMap<String, (Origin, Loaded)>,
}

impl Graph {
    fn build(
        root: &Loaded,
        register: Option<&Path>,
        choice: &BTreeMap<String, Version>,
    ) -> Result<Graph, ResolveError> {
        let mut graph = Graph::default();
        let mut queue: Vec<(String, Loaded)> = vec![(root.manifest.name.clone(), root.clone())];
        let mut seen: BTreeSet<String> = BTreeSet::new();
        seen.insert(root.manifest.name.clone());
        while let Some((owner, package)) = queue.pop() {
            for dep in &package.manifest.dependencies {
                let (origin, loaded) = match &dep.source {
                    Source::Path(relative) => {
                        let dir = package.dir.join(relative);
                        // The same folder reached by two routes is one package.
                        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
                        let loaded = registry::load(&dir).map_err(|e| error(e.clone(), e))?;
                        if loaded.manifest.name != dep.name {
                            return Err(error(
                                format!(
                                    "{owner} asks for '{}' at {relative}, but that folder holds '{}'",
                                    dep.name, loaded.manifest.name
                                ),
                                format!(
                                    "{owner} ber om '{}' i {relative}, men den mappen har '{}'",
                                    dep.name, loaded.manifest.name
                                ),
                            ));
                        }
                        (Origin::Path(dir), loaded)
                    }
                    Source::Register(requirement) => {
                        let Some(register) = register else {
                            return Err(error(
                                format!(
                                    "{owner} depends on '{}' from a register; give one with --register or VARDE_REGISTER",
                                    dep.name
                                ),
                                format!(
                                    "{owner} avhenger av '{}' fra et register; oppgi ett med --register eller VARDE_REGISTER",
                                    dep.name
                                ),
                            ));
                        };
                        graph
                            .requirements
                            .entry(dep.name.clone())
                            .or_default()
                            .push((owner.clone(), *requirement));
                        // Before a version is chosen, only the requirement is known.
                        let Some(version) = choice.get(&dep.name) else {
                            continue;
                        };
                        let loaded = registry::fetch(register, &dep.name, *version)
                            .map_err(|e| error(e.clone(), e))?;
                        (Origin::Register, loaded)
                    }
                };
                if let Some((other_origin, other)) = graph.packages.get(&dep.name) {
                    let same = *other_origin == origin && other.checksum == loaded.checksum;
                    if !same {
                        return Err(error(
                            format!(
                                "the package '{}' is used from two places ({} and {})",
                                dep.name,
                                describe(other_origin),
                                describe(&origin)
                            ),
                            format!(
                                "pakken '{}' brukes fra to steder ({} og {})",
                                dep.name,
                                describe(other_origin),
                                describe(&origin)
                            ),
                        ));
                    }
                    continue;
                }
                if dep.name == root.manifest.name {
                    return Err(error(
                        format!(
                            "a package depends on '{}', which is the root package",
                            dep.name
                        ),
                        format!("en pakke avhenger av '{}', som er rotpakken", dep.name),
                    ));
                }
                graph
                    .packages
                    .insert(dep.name.clone(), (origin, loaded.clone()));
                if seen.insert(dep.name.clone()) {
                    queue.push((dep.name.clone(), loaded));
                }
            }
        }
        Ok(graph)
    }

    /// Orders the packages, dependencies first, and rejects cycles.
    fn finish(self, root: Loaded) -> Result<Resolution, ResolveError> {
        let mut all: BTreeMap<String, (Origin, Loaded)> = self.packages;
        all.insert(root.manifest.name.clone(), (Origin::Root, root));
        let mut done: Vec<String> = Vec::new();
        let mut state: BTreeMap<String, u8> = BTreeMap::new();
        fn visit(
            name: &str,
            all: &BTreeMap<String, (Origin, Loaded)>,
            state: &mut BTreeMap<String, u8>,
            stack: &mut Vec<String>,
            done: &mut Vec<String>,
        ) -> Result<(), ResolveError> {
            match state.get(name) {
                Some(2) => return Ok(()),
                Some(1) => {
                    let at = stack.iter().position(|n| n == name).unwrap_or(0);
                    let mut cycle = stack[at..].to_vec();
                    cycle.push(name.to_string());
                    return Err(error(
                        format!(
                            "the packages depend on each other in a circle: {}",
                            cycle.join(" -> ")
                        ),
                        format!(
                            "pakkene avhenger av hverandre i ring: {}",
                            cycle.join(" -> ")
                        ),
                    ));
                }
                _ => {}
            }
            state.insert(name.to_string(), 1);
            stack.push(name.to_string());
            let mut deps: Vec<&str> = all[name]
                .1
                .manifest
                .dependencies
                .iter()
                .map(|d| d.name.as_str())
                .collect();
            deps.sort();
            for dep in deps {
                visit(dep, all, state, stack, done)?;
            }
            stack.pop();
            state.insert(name.to_string(), 2);
            done.push(name.to_string());
            Ok(())
        }
        let root_name = all
            .iter()
            .find(|(_, (o, _))| *o == Origin::Root)
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        visit(&root_name, &all, &mut state, &mut Vec::new(), &mut done)?;
        let packages = done
            .into_iter()
            .map(|name| {
                let (origin, package) = all.remove(&name).expect("visited");
                let mut dependencies: Vec<String> = package
                    .manifest
                    .dependencies
                    .iter()
                    .map(|d| d.name.clone())
                    .collect();
                dependencies.sort();
                Resolved {
                    name,
                    version: package.manifest.version,
                    origin,
                    checksum: package.checksum.clone(),
                    dependencies,
                    package,
                }
            })
            .collect();
        Ok(Resolution { packages })
    }
}

fn describe(origin: &Origin) -> String {
    match origin {
        Origin::Root => "the root".into(),
        Origin::Register => "the register".into(),
        Origin::Path(p) => p.display().to_string(),
    }
}
