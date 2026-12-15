// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Versions and version requirements for packages (V13.1, D179).
//!
//! A version is `major.minor.patch`, three numbers, no pre-release tags. A
//! requirement is one of `*`, `=1.2.3`, `^1.2`, `~1.2`, `>=1.2`, or a bare
//! `1.2.3` (the same as `^1.2.3`). Missing minor and patch numbers count as 0.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// `1.2.3` exactly: three numbers without signs or leading zeros.
    pub fn parse(text: &str) -> Result<Version, String> {
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() != 3 {
            return Err(format!("'{text}' is not a version (major.minor.patch)"));
        }
        let mut n = [0u32; 3];
        for (slot, part) in n.iter_mut().zip(&parts) {
            *slot = number(part).ok_or_else(|| format!("'{text}' is not a version"))?;
        }
        Ok(Version {
            major: n[0],
            minor: n[1],
            patch: n[2],
        })
    }
}

fn number(part: &str) -> Option<u32> {
    let plain = !part.is_empty()
        && part.bytes().all(|b| b.is_ascii_digit())
        && (part == "0" || !part.starts_with('0'));
    if plain { part.parse().ok() } else { None }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Any,
    Exact,
    /// Same major version (or, below 1.0, same minor version), at least this.
    Caret,
    /// Same major and minor version, at least this.
    Tilde,
    AtLeast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Requirement {
    kind: Kind,
    base: Version,
}

impl Requirement {
    pub fn parse(text: &str) -> Result<Requirement, String> {
        let text = text.trim();
        let (kind, rest) = if text == "*" {
            return Ok(Requirement {
                kind: Kind::Any,
                base: Version {
                    major: 0,
                    minor: 0,
                    patch: 0,
                },
            });
        } else if let Some(rest) = text.strip_prefix(">=") {
            (Kind::AtLeast, rest)
        } else if let Some(rest) = text.strip_prefix('=') {
            (Kind::Exact, rest)
        } else if let Some(rest) = text.strip_prefix('^') {
            (Kind::Caret, rest)
        } else if let Some(rest) = text.strip_prefix('~') {
            (Kind::Tilde, rest)
        } else {
            (Kind::Caret, text)
        };
        let rest = rest.trim();
        let mut padded = rest.to_string();
        // `^1` and `^1.2` mean `^1.0.0` and `^1.2.0`; `=` needs all three.
        if kind != Kind::Exact {
            for _ in rest.split('.').count()..3 {
                padded.push_str(".0");
            }
        }
        let base = Version::parse(&padded)
            .map_err(|_| format!("'{text}' is not a version requirement"))?;
        Ok(Requirement { kind, base })
    }

    pub fn matches(&self, v: Version) -> bool {
        let b = self.base;
        match self.kind {
            Kind::Any => true,
            Kind::Exact => v == b,
            Kind::AtLeast => v >= b,
            Kind::Tilde => v >= b && v.major == b.major && v.minor == b.minor,
            Kind::Caret if b.major > 0 => v >= b && v.major == b.major,
            Kind::Caret if b.minor > 0 => v >= b && v.major == 0 && v.minor == b.minor,
            Kind::Caret => v >= b && v.major == 0 && v.minor == 0 && v.patch == b.patch,
        }
    }

    /// The highest of `versions` that fits, if any.
    pub fn best(&self, versions: &[Version]) -> Option<Version> {
        versions.iter().copied().filter(|v| self.matches(*v)).max()
    }
}

impl fmt::Display for Requirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            Kind::Any => write!(f, "*"),
            Kind::Exact => write!(f, "={}", self.base),
            Kind::Caret => write!(f, "^{}", self.base),
            Kind::Tilde => write!(f, "~{}", self.base),
            Kind::AtLeast => write!(f, ">={}", self.base),
        }
    }
}
