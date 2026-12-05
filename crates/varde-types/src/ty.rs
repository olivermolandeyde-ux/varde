// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Types and the table that interns them (docs/spec.md, section 4).
//!
//! Every type is stored once and named by a `TyId`, so comparing two types
//! is comparing two numbers.

use std::collections::HashMap;

/// A type, by its index in `Types`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TyId(pub u32);

/// A declared type, function or generic parameter, by its index in the
/// checker's declaration table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeclId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Prim {
    Int,
    Int8,
    Int16,
    Int32,
    Int64,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    Float,
    Float32,
    Bool,
    String,
    Char,
}

impl Prim {
    pub const ALL: [Prim; 14] = [
        Prim::Int,
        Prim::Int8,
        Prim::Int16,
        Prim::Int32,
        Prim::Int64,
        Prim::UInt8,
        Prim::UInt16,
        Prim::UInt32,
        Prim::UInt64,
        Prim::Float,
        Prim::Float32,
        Prim::Bool,
        Prim::String,
        Prim::Char,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Prim::Int => "Int",
            Prim::Int8 => "Int8",
            Prim::Int16 => "Int16",
            Prim::Int32 => "Int32",
            Prim::Int64 => "Int64",
            Prim::UInt8 => "UInt8",
            Prim::UInt16 => "UInt16",
            Prim::UInt32 => "UInt32",
            Prim::UInt64 => "UInt64",
            Prim::Float => "Float",
            Prim::Float32 => "Float32",
            Prim::Bool => "Bool",
            Prim::String => "String",
            Prim::Char => "Char",
        }
    }

    pub fn is_integer(self) -> bool {
        !matches!(
            self,
            Prim::Float | Prim::Float32 | Prim::Bool | Prim::String | Prim::Char
        )
    }

    pub fn is_float(self) -> bool {
        matches!(self, Prim::Float | Prim::Float32)
    }

    pub fn is_number(self) -> bool {
        self.is_integer() || self.is_float()
    }
}

/// How a function may run (docs/spec.md §8).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FnTy {
    pub params: Vec<TyId>,
    pub ret: TyId,
    pub is_async: bool,
    pub blocking: bool,
    pub throws: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    /// The type of something that already has an error. It fits anywhere,
    /// so one mistake gives one message.
    Error,
    /// The type of `return`, `throw`, `break` and traps: no value at all.
    Never,
    /// `()`, also called `Void`.
    Void,
    Prim(Prim),
    Tuple(Vec<TyId>),
    Optional(TyId),
    Array(TyId),
    Dict(TyId, TyId),
    Fn(FnTy),
    /// A declared struct, class, enum, protocol, handle, app, component or
    /// service, with its type arguments.
    Named(DeclId, Vec<TyId>),
    /// A generic parameter inside the declaration that introduced it.
    Param(DeclId),
    /// An unknown the checker is solving for.
    Var(u32),
    /// A type used as a value: `Punkt` in `Punkt(x: 1.0)` or `Form.sirkel`.
    Meta(TyId),
}

/// The interning table.
#[derive(Debug, Default)]
pub struct Types {
    list: Vec<Ty>,
    index: HashMap<Ty, TyId>,
}

impl Types {
    pub fn new() -> Self {
        let mut types = Types::default();
        // Fixed ids for the types the checker uses everywhere.
        for ty in [Ty::Error, Ty::Never, Ty::Void] {
            types.intern(ty);
        }
        for prim in Prim::ALL {
            types.intern(Ty::Prim(prim));
        }
        types
    }

    pub const ERROR: TyId = TyId(0);
    pub const NEVER: TyId = TyId(1);
    pub const VOID: TyId = TyId(2);

    pub fn prim(p: Prim) -> TyId {
        let at = Prim::ALL.iter().position(|q| *q == p).unwrap_or(0);
        TyId(3 + at as u32)
    }

    pub fn intern(&mut self, ty: Ty) -> TyId {
        if let Some(&id) = self.index.get(&ty) {
            return id;
        }
        let id = TyId(self.list.len() as u32);
        self.list.push(ty.clone());
        self.index.insert(ty, id);
        id
    }

    pub fn get(&self, id: TyId) -> &Ty {
        &self.list[id.0 as usize]
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn optional(&mut self, inner: TyId) -> TyId {
        self.intern(Ty::Optional(inner))
    }

    pub fn array(&mut self, element: TyId) -> TyId {
        self.intern(Ty::Array(element))
    }

    pub fn tuple(&mut self, items: Vec<TyId>) -> TyId {
        if items.is_empty() {
            Self::VOID
        } else {
            self.intern(Ty::Tuple(items))
        }
    }

    pub fn func(&mut self, f: FnTy) -> TyId {
        self.intern(Ty::Fn(f))
    }

    /// Replaces every `Param` in `ty` by its entry in `map`.
    pub fn subst(&mut self, ty: TyId, map: &HashMap<DeclId, TyId>) -> TyId {
        if map.is_empty() {
            return ty;
        }
        let mapped = match self.get(ty).clone() {
            Ty::Param(p) => return map.get(&p).copied().unwrap_or(ty),
            Ty::Tuple(items) => Ty::Tuple(items.iter().map(|t| self.subst(*t, map)).collect()),
            Ty::Optional(t) => Ty::Optional(self.subst(t, map)),
            Ty::Array(t) => Ty::Array(self.subst(t, map)),
            Ty::Dict(k, v) => Ty::Dict(self.subst(k, map), self.subst(v, map)),
            Ty::Fn(f) => Ty::Fn(FnTy {
                params: f.params.iter().map(|t| self.subst(*t, map)).collect(),
                ret: self.subst(f.ret, map),
                ..f
            }),
            Ty::Named(d, args) => Ty::Named(d, args.iter().map(|t| self.subst(*t, map)).collect()),
            Ty::Meta(t) => Ty::Meta(self.subst(t, map)),
            _ => return ty,
        };
        self.intern(mapped)
    }

    /// Whether `ty` contains an unsolved variable.
    pub fn has_vars(&self, ty: TyId) -> bool {
        match self.get(ty) {
            Ty::Var(_) => true,
            Ty::Tuple(items) => items.iter().any(|t| self.has_vars(*t)),
            Ty::Optional(t) | Ty::Array(t) | Ty::Meta(t) => self.has_vars(*t),
            Ty::Dict(k, v) => self.has_vars(*k) || self.has_vars(*v),
            Ty::Fn(f) => f.params.iter().any(|t| self.has_vars(*t)) || self.has_vars(f.ret),
            Ty::Named(_, args) => args.iter().any(|t| self.has_vars(*t)),
            _ => false,
        }
    }

    /// The type as the user writes it. `name` gives declared names.
    pub fn show(&self, ty: TyId, name: &dyn Fn(DeclId) -> String) -> String {
        let list = |items: &[TyId]| {
            items
                .iter()
                .map(|t| self.show(*t, name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match self.get(ty) {
            Ty::Error => "<error>".into(),
            Ty::Never => "Never".into(),
            Ty::Void => "()".into(),
            Ty::Prim(p) => p.name().into(),
            Ty::Tuple(items) => format!("({})", list(items)),
            Ty::Optional(t) => {
                let inner = self.show(*t, name);
                if matches!(self.get(*t), Ty::Fn(_)) {
                    format!("({inner})?")
                } else {
                    inner + "?"
                }
            }
            Ty::Array(t) => format!("[{}]", self.show(*t, name)),
            Ty::Dict(k, v) => format!("[{}: {}]", self.show(*k, name), self.show(*v, name)),
            Ty::Fn(f) => {
                let mut out = String::new();
                if f.is_async {
                    out.push_str("async ");
                }
                if f.blocking {
                    out.push_str("blocking ");
                }
                out.push_str(&format!("({})", list(&f.params)));
                if f.throws {
                    out.push_str(" throws");
                }
                out + " -> " + &self.show(f.ret, name)
            }
            Ty::Named(d, args) if args.is_empty() => name(*d),
            Ty::Named(d, args) => format!("{}<{}>", name(*d), list(args)),
            Ty::Param(d) => name(*d),
            Ty::Var(_) => "_".into(),
            Ty::Meta(t) => format!("{}.Type", self.show(*t, name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning_gives_one_id_per_type() {
        let mut t = Types::new();
        let int = Types::prim(Prim::Int);
        assert_eq!(t.get(int), &Ty::Prim(Prim::Int));
        assert_eq!(t.get(Types::prim(Prim::Char)), &Ty::Prim(Prim::Char));
        let a = t.array(int);
        let b = t.array(int);
        assert_eq!(a, b);
        assert_ne!(t.optional(a), a);
        assert_eq!(t.tuple(vec![]), Types::VOID);
    }

    #[test]
    fn substitution_and_display() {
        let mut t = Types::new();
        let p = t.intern(Ty::Param(DeclId(7)));
        let opt = t.optional(p);
        let f = t.func(FnTy {
            params: vec![p],
            ret: opt,
            is_async: true,
            blocking: false,
            throws: true,
        });
        let names = |d: DeclId| {
            if d.0 == 7 {
                "T".to_string()
            } else {
                "?".to_string()
            }
        };
        assert_eq!(t.show(f, &names), "async (T) throws -> T?");
        let map = HashMap::from([(DeclId(7), Types::prim(Prim::String))]);
        let g = t.subst(f, &map);
        assert_eq!(t.show(g, &names), "async (String) throws -> String?");
        let fopt = t.optional(f);
        assert_eq!(t.show(fopt, &names), "(async (T) throws -> T?)?");
        let v = t.intern(Ty::Var(0));
        let d = t.intern(Ty::Dict(Types::prim(Prim::String), v));
        assert!(t.has_vars(d) && !t.has_vars(g));
        assert_eq!(t.show(d, &names), "[String: _]");
    }
}
