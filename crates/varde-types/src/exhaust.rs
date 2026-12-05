// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Does a `match` cover every value? (docs/spec.md §4)
//!
//! Patterns are reduced to constructors and wildcards, and a value no row
//! matches is searched for, column by column. Types with finitely many
//! constructors (enums, `Bool`, optionals, tuples) can be covered case by
//! case; numbers and strings only by a wildcard or a binding.

use varde_syntax::{Arm, ExprKind, Pattern, PatternKind};

use crate::body::Body;
use crate::env::Kind;
use crate::ty::{Ty, TyId, Types};

#[derive(Clone, Debug)]
enum Pat {
    Any,
    Ctor(usize, Vec<Pat>),
    /// A literal, range or `is` test: never covers a whole type.
    Partial,
}

struct Ctor {
    name: String,
    fields: Vec<TyId>,
}

/// The constructors of a type, or `None` if it has too many to list.
fn ctors(b: &mut Body, ty: TyId) -> Option<Vec<Ctor>> {
    let ty = b.resolve(ty);
    match b.env.types.get(ty).clone() {
        Ty::Prim(crate::ty::Prim::Bool) => Some(vec![
            Ctor {
                name: "true".into(),
                fields: vec![],
            },
            Ctor {
                name: "false".into(),
                fields: vec![],
            },
        ]),
        Ty::Optional(t) => Some(vec![
            Ctor {
                name: ".some".into(),
                fields: vec![t],
            },
            Ctor {
                name: "nil".into(),
                fields: vec![],
            },
        ]),
        Ty::Void => Some(vec![Ctor {
            name: String::new(),
            fields: vec![],
        }]),
        Ty::Tuple(items) => Some(vec![Ctor {
            name: String::new(),
            fields: items,
        }]),
        Ty::Named(d, args) => {
            let info = b.env.ty_info(d)?.clone();
            if info.kind != Kind::Enum {
                return None;
            }
            let subst = info.generics.iter().copied().zip(args).collect();
            Some(
                info.cases
                    .iter()
                    .map(|c| Ctor {
                        name: format!(".{}", c.name),
                        fields: c
                            .fields
                            .iter()
                            .map(|(_, t)| b.env.types.subst(*t, &subst))
                            .collect(),
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

fn lower(b: &mut Body, p: &Pattern, ty: TyId) -> Pat {
    let ty = b.resolve(ty);
    match &p.kind {
        PatternKind::Wildcard | PatternKind::Bind(_) => Pat::Any,
        PatternKind::Literal(e) => {
            let Some(cs) = ctors(b, ty) else {
                return Pat::Partial;
            };
            // `true` against a `Bool?` means `.some(true)`.
            if let Ty::Optional(inner) = b.env.types.get(ty).clone()
                && !matches!(e.kind, ExprKind::Nil)
            {
                return Pat::Ctor(0, vec![lower(b, p, inner)]);
            }
            let name = match &e.kind {
                ExprKind::Bool(true) => "true",
                ExprKind::Bool(false) => "false",
                ExprKind::Nil => "nil",
                _ => return Pat::Partial,
            };
            match cs.iter().position(|c| c.name == name) {
                Some(i) => Pat::Ctor(i, vec![]),
                None => Pat::Partial,
            }
        }
        PatternKind::Range { .. } | PatternKind::Is(_) => Pat::Partial,
        PatternKind::Tuple(items) => {
            let Some(cs) = ctors(b, ty) else {
                return Pat::Partial;
            };
            let fields = cs.first().map(|c| c.fields.clone()).unwrap_or_default();
            if fields.len() != items.len() {
                return Pat::Partial;
            }
            Pat::Ctor(
                0,
                items
                    .iter()
                    .zip(fields)
                    .map(|(i, t)| lower(b, i, t))
                    .collect(),
            )
        }
        PatternKind::Case { name, args, .. } => {
            let Some(cs) = ctors(b, ty) else {
                return Pat::Partial;
            };
            let wanted = if name.name == "none" {
                "nil".to_string()
            } else {
                format!(".{}", name.name)
            };
            let Some(i) = cs.iter().position(|c| c.name == wanted) else {
                return Pat::Partial;
            };
            let fields = cs[i].fields.clone();
            let subs = if args.is_empty() {
                vec![Pat::Any; fields.len()]
            } else {
                // A wrong number of fields is reported elsewhere; here the
                // row must still have one entry per field.
                let arity = fields.len();
                let mut subs: Vec<Pat> = args
                    .iter()
                    .zip(fields)
                    .map(|(a, t)| lower(b, &a.pattern, t))
                    .collect();
                subs.resize(arity, Pat::Any);
                subs
            };
            Pat::Ctor(i, subs)
        }
    }
}

/// A value vector no row matches, as written patterns, or `None`.
fn witness(b: &mut Body, tys: &[TyId], rows: &[Vec<Pat>], depth: u32) -> Option<Vec<String>> {
    let Some((&first, rest)) = tys.split_first() else {
        return if rows.is_empty() { Some(vec![]) } else { None };
    };
    // No row left: any value is uncovered.
    if rows.is_empty() {
        return Some(vec!["_".to_string(); tys.len()]);
    }
    // Very deep nesting: give up proving and assume it is covered.
    if depth > 32 {
        return None;
    }
    // Only wildcards in this column: splitting it into cases cannot help,
    // and doing so anyway is exponential for recursive enums.
    let only_wildcards = rows.iter().all(|r| matches!(r[0], Pat::Any));
    match if only_wildcards {
        None
    } else {
        ctors(b, first)
    } {
        Some(cs) => {
            for (i, c) in cs.iter().enumerate() {
                let arity = c.fields.len();
                let specialised: Vec<Vec<Pat>> = rows
                    .iter()
                    .filter_map(|row| match &row[0] {
                        Pat::Any => Some(
                            vec![Pat::Any; arity]
                                .into_iter()
                                .chain(row[1..].iter().cloned())
                                .collect(),
                        ),
                        Pat::Ctor(j, subs) if *j == i => Some(
                            subs.iter()
                                .cloned()
                                .chain(row[1..].iter().cloned())
                                .collect(),
                        ),
                        _ => None,
                    })
                    .collect();
                let sub_tys: Vec<TyId> = c
                    .fields
                    .iter()
                    .copied()
                    .chain(rest.iter().copied())
                    .collect();
                if let Some(w) = witness(b, &sub_tys, &specialised, depth + 1) {
                    let (fields, tail) = w.split_at(arity);
                    let shown = match (c.name.as_str(), arity) {
                        ("", _) => format!("({})", fields.join(", ")),
                        (n, 0) => n.to_string(),
                        (n, _) => format!("{n}({})", fields.join(", ")),
                    };
                    return Some(std::iter::once(shown).chain(tail.iter().cloned()).collect());
                }
            }
            None
        }
        None => {
            let defaults: Vec<Vec<Pat>> = rows
                .iter()
                .filter(|r| matches!(r[0], Pat::Any))
                .map(|r| r[1..].to_vec())
                .collect();
            witness(b, rest, &defaults, depth + 1)
                .map(|w| std::iter::once("_".to_string()).chain(w).collect())
        }
    }
}

/// The values of type `ty` that no arm covers, one entry per top-level
/// case (empty if the `match` is complete). Arms with a guard do not count.
pub fn missing(b: &mut Body, ty: TyId, arms: &[Arm]) -> Vec<String> {
    let ty = b.resolve(ty);
    if ty == Types::ERROR || matches!(b.env.types.get(ty), Ty::Var(_)) {
        return vec![];
    }
    let mut rows = Vec::new();
    for arm in arms.iter().filter(|a| a.guard.is_none()) {
        for p in &arm.patterns {
            rows.push(vec![lower(b, p, ty)]);
        }
    }
    // List every uncovered top-level case, not just the first.
    match ctors(b, ty) {
        Some(cs) if cs.len() > 1 => {
            let mut out = Vec::new();
            for (i, c) in cs.iter().enumerate() {
                let arity = c.fields.len();
                let specialised: Vec<Vec<Pat>> = rows
                    .iter()
                    .filter_map(|row| match &row[0] {
                        Pat::Any => Some(vec![Pat::Any; arity]),
                        Pat::Ctor(j, subs) if *j == i => Some(subs.clone()),
                        _ => None,
                    })
                    .collect();
                if let Some(w) = witness(b, &c.fields, &specialised, 1) {
                    out.push(if arity == 0 {
                        c.name.clone()
                    } else {
                        format!("{}({})", c.name, w.join(", "))
                    });
                }
            }
            out
        }
        _ => witness(b, &[ty], &rows, 0).unwrap_or_default(),
    }
}
