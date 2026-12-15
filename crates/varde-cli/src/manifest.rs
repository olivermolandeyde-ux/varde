// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `varde.pkg`: the manifest of a package (V13.2, D179).
//!
//! ```text
//! navn = "dato"
//! versjon = "1.2.0"
//!
//! [avhengigheter]
//! kalender = "^1.0"
//! tid = { sti = "../tid" }
//! ```
//!
//! One `key = value` per line, `#` starts a comment, values are quoted
//! strings. The English words `name`, `version`, `[dependencies]` and `path`
//! mean the same. A dependency is a version requirement (looked up in a
//! register) or a path to a package folder.

use crate::semver::{Requirement, Version};
use varde_syntax::Lang;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A requirement on a version in the register.
    Register(Requirement),
    /// A folder with another package, relative to this manifest.
    Path(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dependency {
    pub name: String,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: Version,
    pub dependencies: Vec<Dependency>,
}

/// An error with the line it was found on (1-based; 0 for the whole file).
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestError {
    pub line: usize,
    pub english: String,
    pub norwegian: String,
}

impl ManifestError {
    pub fn english_text(&self) -> String {
        self.text(Lang::English)
    }

    pub fn norwegian_text(&self) -> String {
        self.text(Lang::Norwegian)
    }

    pub fn text(&self, lang: Lang) -> String {
        let message = match lang {
            Lang::English => &self.english,
            Lang::Norwegian => &self.norwegian,
        };
        if self.line == 0 {
            message.clone()
        } else {
            let word = if lang == Lang::Norwegian {
                "linje"
            } else {
                "line"
            };
            format!("{word} {}: {message}", self.line)
        }
    }
}

fn error(line: usize, english: impl Into<String>, norwegian: impl Into<String>) -> ManifestError {
    ManifestError {
        line,
        english: english.into(),
        norwegian: norwegian.into(),
    }
}

/// A package name: a lower-case letter, then lower-case letters, digits and
/// `_`, at most 64 characters. It is also what `import` writes.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    // `tindr` and `varde` are the standard library's import roots.
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && !matches!(name, "tindr" | "varde")
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The line without a `#` comment; a `#` inside quotes is text.
fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (at, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return &line[..at],
            _ => {}
        }
    }
    line
}

/// A double-quoted string without escapes; the rest of the text after it.
fn quoted(text: &str) -> Option<(&str, &str)> {
    let inner = text.strip_prefix('"')?;
    let end = inner.find('"')?;
    Some((&inner[..end], &inner[end + 1..]))
}

pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
    let mut name: Option<String> = None;
    let mut version: Option<Version> = None;
    let mut dependencies: Vec<Dependency> = Vec::new();
    let mut in_dependencies = false;
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let content = strip_comment(raw).trim();
        if content.is_empty() {
            continue;
        }
        if let Some(section) = content.strip_prefix('[') {
            match section.strip_suffix(']').map(str::trim) {
                Some("avhengigheter" | "dependencies") => in_dependencies = true,
                _ => {
                    return Err(error(
                        line,
                        format!("unknown section '{content}' (expected [avhengigheter])"),
                        format!("ukjent seksjon '{content}' (venter [avhengigheter])"),
                    ));
                }
            }
            continue;
        }
        let Some((key, value)) = content.split_once('=') else {
            return Err(error(
                line,
                "expected `key = value`",
                "forventet `nøkkel = verdi`",
            ));
        };
        let (key, value) = (key.trim(), value.trim());
        if in_dependencies {
            if !valid_name(key) {
                return Err(error(
                    line,
                    format!("'{key}' is not a package name"),
                    format!("'{key}' er ikke et pakkenavn"),
                ));
            }
            if dependencies.iter().any(|d| d.name == key) {
                return Err(error(
                    line,
                    format!("the dependency '{key}' is listed twice"),
                    format!("avhengigheten '{key}' står to ganger"),
                ));
            }
            let source = dependency_source(value, line)?;
            dependencies.push(Dependency {
                name: key.to_string(),
                source,
            });
            continue;
        }
        let Some((text, rest)) = quoted(value) else {
            return Err(error(
                line,
                format!("the value of '{key}' must be a string in quotes"),
                format!("verdien til '{key}' må være en tekst i anførselstegn"),
            ));
        };
        if !rest.trim().is_empty() {
            return Err(error(
                line,
                "unexpected text after the value",
                "uventet tekst etter verdien",
            ));
        }
        match key {
            "navn" | "name" => {
                if name.is_some() {
                    return Err(error(line, "'navn' is set twice", "'navn' står to ganger"));
                }
                if !valid_name(text) {
                    return Err(error(
                        line,
                        format!(
                            "'{text}' is not a package name (lower-case letters, digits and _, starting with a letter)"
                        ),
                        format!(
                            "'{text}' er ikke et pakkenavn (små bokstaver, sifre og _, først en bokstav)"
                        ),
                    ));
                }
                name = Some(text.to_string());
            }
            "versjon" | "version" => {
                if version.is_some() {
                    return Err(error(
                        line,
                        "'versjon' is set twice",
                        "'versjon' står to ganger",
                    ));
                }
                version = Some(Version::parse(text).map_err(|e| {
                    error(
                        line,
                        e,
                        format!("'{text}' er ikke en versjon (major.minor.patch)"),
                    )
                })?);
            }
            other => {
                return Err(error(
                    line,
                    format!("unknown key '{other}'"),
                    format!("ukjent nøkkel '{other}'"),
                ));
            }
        }
    }
    let name =
        name.ok_or_else(|| error(0, "the manifest has no 'navn'", "manifestet mangler 'navn'"))?;
    let version = version.ok_or_else(|| {
        error(
            0,
            "the manifest has no 'versjon'",
            "manifestet mangler 'versjon'",
        )
    })?;
    if dependencies.iter().any(|d| d.name == name) {
        return Err(error(
            0,
            format!("the package '{name}' depends on itself"),
            format!("pakken '{name}' avhenger av seg selv"),
        ));
    }
    dependencies.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Manifest {
        name,
        version,
        dependencies,
    })
}

fn dependency_source(value: &str, line: usize) -> Result<Source, ManifestError> {
    if let Some((text, rest)) = quoted(value) {
        if !rest.trim().is_empty() {
            return Err(error(
                line,
                "unexpected text after the value",
                "uventet tekst etter verdien",
            ));
        }
        return Requirement::parse(text).map(Source::Register).map_err(|e| {
            error(
                line,
                e,
                format!("'{text}' er ikke et versjonskrav (for eksempel \"^1.2\")"),
            )
        });
    }
    let table = value
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .map(str::trim);
    if let Some(table) = table
        && let Some((key, path)) = table.split_once('=')
        && matches!(key.trim(), "sti" | "path")
        && let Some((path, rest)) = quoted(path.trim())
        && rest.trim().is_empty()
        && !path.is_empty()
        && !path.contains('\\')
    {
        return Ok(Source::Path(path.to_string()));
    }
    Err(error(
        line,
        "a dependency is \"requirement\" or { sti = \"folder\" }",
        "en avhengighet er \"krav\" eller { sti = \"mappe\" }",
    ))
}

/// The manifest as text (dependencies sorted by name), so that
/// `parse(write(m)) == m`.
pub fn write(m: &Manifest) -> String {
    let mut out = format!("navn = \"{}\"\nversjon = \"{}\"\n", m.name, m.version);
    if !m.dependencies.is_empty() {
        out.push_str("\n[avhengigheter]\n");
        let mut sorted: Vec<&Dependency> = m.dependencies.iter().collect();
        sorted.sort_by(|a, b| a.name.cmp(&b.name));
        for d in sorted {
            match &d.source {
                Source::Register(r) => out.push_str(&format!("{} = \"{r}\"\n", d.name)),
                Source::Path(p) => out.push_str(&format!("{} = {{ sti = \"{p}\" }}\n", d.name)),
            }
        }
    }
    out
}
