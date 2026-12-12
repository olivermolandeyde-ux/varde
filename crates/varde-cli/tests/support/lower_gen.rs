// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A seeded generator of small programs over numbers, text, `if`, loops and
//! functions for the lowering tests (plan v10.5 §5). The programs only have
//! to check and lower; they are never run, so a division by zero is
//! harmless.

/// The types the generator uses.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum T {
    Int,
    Float,
    Bool,
    Str,
    I8,
    U8,
    I16,
    I32,
    U32,
    U64,
    F32,
}

const ALL_TYPES: [T; 11] = [
    T::Int,
    T::Float,
    T::Bool,
    T::Str,
    T::I8,
    T::U8,
    T::I16,
    T::I32,
    T::U32,
    T::U64,
    T::F32,
];

impl T {
    fn name(self) -> &'static str {
        match self {
            T::Int => "Int",
            T::Float => "Float",
            T::Bool => "Bool",
            T::Str => "String",
            T::I8 => "Int8",
            T::U8 => "UInt8",
            T::I16 => "Int16",
            T::I32 => "Int32",
            T::U32 => "UInt32",
            T::U64 => "UInt64",
            T::F32 => "Float32",
        }
    }

    fn is_signed(self) -> bool {
        matches!(self, T::Int | T::I8 | T::I16 | T::I32)
    }
}

pub struct Gen {
    state: u64,
    next_name: u32,
    /// Variables in scope: name, type, mutable.
    vars: Vec<(String, T, bool)>,
    /// Functions defined so far: name, parameter types, result.
    funcs: Vec<(String, Vec<T>, T)>,
    loops: u32,
}

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1),
            next_name: 0,
            vars: Vec::new(),
            funcs: Vec::new(),
            loops: 0,
        }
    }

    fn r(&mut self, n: u64) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.state >> 33) % n
    }

    fn any_type(&mut self) -> T {
        ALL_TYPES[self.r(ALL_TYPES.len() as u64) as usize]
    }

    fn fresh(&mut self) -> String {
        self.next_name += 1;
        format!("v{}", self.next_name)
    }

    fn pick_var(&mut self, t: T) -> Option<String> {
        let found: Vec<String> = self
            .vars
            .iter()
            .filter(|(_, vt, _)| *vt == t)
            .map(|(n, _, _)| n.clone())
            .collect();
        if found.is_empty() {
            None
        } else {
            let i = self.r(found.len() as u64) as usize;
            Some(found[i].clone())
        }
    }

    fn literal(&mut self, t: T) -> String {
        match t {
            T::Bool => if self.r(2) == 0 { "true" } else { "false" }.to_string(),
            T::Str => {
                let words = ["a", "bc", "hei", "æøå", "x y", ""];
                format!("\"{}\"", words[self.r(words.len() as u64) as usize])
            }
            T::Float | T::F32 => format!("{}.{}", self.r(50), self.r(10)),
            _ => format!("{}", self.r(100)),
        }
    }

    fn expr(&mut self, t: T, depth: u32) -> String {
        if depth == 0 {
            return self.atom(t);
        }
        let d = depth - 1;
        match t {
            T::Bool => match self.r(7) {
                0 => self.atom(t),
                1 => {
                    let ct = [T::Int, T::Float, T::U8, T::I32, T::U64, T::Str][self.r(6) as usize];
                    let op = ["<", "<=", ">", ">=", "==", "!="][self.r(6) as usize];
                    format!("({} {} {})", self.expr(ct, d), op, self.expr(ct, d))
                }
                2 => format!("({} && {})", self.expr(t, d), self.expr(t, d)),
                3 => format!("({} || {})", self.expr(t, d), self.expr(t, d)),
                4 => format!("!{}", self.expr(t, d)),
                5 => format!("{}.erTom", self.paren(T::Str, d)),
                _ => format!("{}.inneholder(\"a\")", self.paren(T::Str, d)),
            },
            T::Str => match self.r(6) {
                0 => self.atom(t),
                1 => format!("({} + {})", self.expr(t, d), self.expr(t, d)),
                2 => {
                    let it = self.any_type();
                    format!("\"<\\({})>\"", self.expr(it, d))
                }
                3 => format!("{}.store()", self.paren(T::Str, d)),
                4 => format!("{}.gjentatt(2)", self.paren(T::Str, d)),
                _ => self.if_expr(t, d),
            },
            T::Float | T::F32 => match self.r(8) {
                0 => self.atom(t),
                1 | 2 => {
                    let op = ["+", "-", "*", "/"][self.r(4) as usize];
                    format!("({} {} {})", self.expr(t, d), op, self.expr(t, d))
                }
                3 => format!("-{}", self.atom(t)),
                4 if t == T::Float => format!("Float({})", self.expr(T::Int, d)),
                5 if t == T::Float => format!("{}.sqrt()", self.paren(t, d)),
                6 if t == T::Float => format!("{}.avrundet()", self.paren(t, d)),
                7 if t == T::F32 => format!("Float32({})", self.expr(T::Float, d)),
                _ => self.if_expr(t, d),
            },
            _ => match self.r(11) {
                0 => self.atom(t),
                1..=3 => {
                    let op = ["+", "-", "*", "/", "%"][self.r(5) as usize];
                    format!("({} {} {})", self.expr(t, d), op, self.expr(t, d))
                }
                4 => {
                    let op = ["&", "|", "^"][self.r(3) as usize];
                    format!("({} {} {})", self.expr(t, d), op, self.expr(t, d))
                }
                5 => {
                    let op = ["<<", ">>"][self.r(2) as usize];
                    format!("({} {} {})", self.expr(t, d), op, self.r(4))
                }
                6 if t.is_signed() => format!("-{}", self.atom(t)),
                7 => {
                    let from = [T::Int, T::U8, T::I32, T::U64, T::Float][self.r(5) as usize];
                    if from == T::Float && t == T::U64 {
                        self.atom(t)
                    } else {
                        format!("{}({})", t.name(), self.expr(from, d))
                    }
                }
                8 if t == T::Int => format!("{}.antall", self.paren(T::Str, d)),
                9 => self.call_or_atom(t, d),
                _ => self.if_expr(t, d),
            },
        }
    }

    fn paren(&mut self, t: T, d: u32) -> String {
        format!("({})", self.expr(t, d))
    }

    fn if_expr(&mut self, t: T, d: u32) -> String {
        format!(
            "(if {} {{ {} }} else {{ {} }})",
            self.expr(T::Bool, d),
            self.expr(t, d),
            self.expr(t, d)
        )
    }

    fn atom(&mut self, t: T) -> String {
        if self.r(3) > 0
            && let Some(v) = self.pick_var(t)
        {
            return v;
        }
        self.literal(t)
    }

    fn call_or_atom(&mut self, t: T, d: u32) -> String {
        let found: Vec<(String, Vec<T>, T)> =
            self.funcs.iter().filter(|f| f.2 == t).cloned().collect();
        if found.is_empty() {
            return self.atom(t);
        }
        let (name, params, _) = found[self.r(found.len() as u64) as usize].clone();
        let args: Vec<String> = params.iter().map(|p| self.expr(*p, d)).collect();
        format!("{}({})", name, args.join(", "))
    }

    /// A block of statements at `indent` levels.
    fn block(&mut self, indent: usize, depth: u32, count: u64) -> String {
        let mark = self.vars.len();
        let mut out = String::new();
        for _ in 0..count {
            out.push_str(&self.stmt(indent, depth));
        }
        self.vars.truncate(mark);
        out
    }

    fn stmt(&mut self, indent: usize, depth: u32) -> String {
        let pad = "    ".repeat(indent);
        match self.r(12) {
            0 | 1 => {
                let t = self.any_type();
                let name = self.fresh();
                let e = self.expr(t, 2);
                let mutable = self.r(2) == 0;
                self.vars.push((name.clone(), t, mutable));
                let kw = if mutable { "var" } else { "let" };
                format!("{pad}{kw} {name}: {} = {e}\n", t.name())
            }
            2 | 3 => {
                let muts: Vec<(String, T)> = self
                    .vars
                    .iter()
                    .filter(|v| v.2)
                    .map(|v| (v.0.clone(), v.1))
                    .collect();
                if muts.is_empty() {
                    return format!("{pad}print(\"{}\")\n", self.next_name);
                }
                let (n, t) = muts[self.r(muts.len() as u64) as usize].clone();
                match t {
                    T::Bool => format!("{pad}{n} = {}\n", self.expr(t, 2)),
                    T::Str => {
                        if self.r(2) == 0 {
                            format!("{pad}{n} += {}\n", self.expr(t, 2))
                        } else {
                            format!("{pad}{n} = {}\n", self.expr(t, 2))
                        }
                    }
                    _ => {
                        let op = ["=", "+=", "-=", "*=", "/="][self.r(5) as usize];
                        format!("{pad}{n} {op} {}\n", self.expr(t, 2))
                    }
                }
            }
            4 | 5 => {
                let t = self.any_type();
                format!("{pad}print(\"\\({})\")\n", self.expr(t, 3))
            }
            6 if depth > 0 => {
                let cond = self.expr(T::Bool, 2);
                let n = 1 + self.r(2);
                let then = self.block(indent + 1, depth - 1, n);
                if self.r(2) == 0 {
                    format!("{pad}if {cond} {{\n{then}{pad}}}\n")
                } else {
                    let n = 1 + self.r(2);
                    let els = self.block(indent + 1, depth - 1, n);
                    format!("{pad}if {cond} {{\n{then}{pad}}} else {{\n{els}{pad}}}\n")
                }
            }
            7 if depth > 0 => {
                let c = self.fresh();
                let n = 1 + self.r(5);
                self.loops += 1;
                self.vars.push((c.clone(), T::Int, false));
                let k = 1 + self.r(3);
                let body = self.block(indent + 1, depth - 1, k);
                self.vars.pop();
                self.loops -= 1;
                format!(
                    "{pad}var {c} = 0\n{pad}while {c} < {n} {{\n{pad}    {c} += 1\n{body}{pad}}}\n"
                )
            }
            8 if depth > 0 => {
                let i = self.fresh();
                let hi = 1 + self.r(6);
                let op = if self.r(2) == 0 { "..<" } else { "..." };
                self.loops += 1;
                self.vars.push((i.clone(), T::Int, false));
                let k = 1 + self.r(3);
                let body = self.block(indent + 1, depth - 1, k);
                self.vars.pop();
                self.loops -= 1;
                format!("{pad}for {i} in 0{op}{hi} {{\n{body}{pad}}}\n")
            }
            9 if self.loops > 0 => {
                let cond = self.expr(T::Bool, 2);
                let kw = if self.r(2) == 0 { "break" } else { "continue" };
                format!("{pad}if {cond} {{ {kw} }}\n")
            }
            10 if depth > 0 => {
                let s = self.fresh();
                let text = self.expr(T::Str, 2);
                self.vars.push((s.clone(), T::Str, false));
                let k = 1 + self.r(2);
                let body = self.block(indent + 1, depth - 1, k);
                self.vars.pop();
                format!(
                    "{pad}let {s} = {text}\n{pad}for ch in {s} {{\n{pad}    print(\"\\(ch)\")\n{body}{pad}}}\n"
                )
            }
            11 => {
                let text = self.expr(T::Str, 2);
                format!("{pad}defer {{ print({text}) }}\n")
            }
            _ => format!("{pad}print(\"{}\")\n", self.r(1000)),
        }
    }

    /// A function with up to three parameters, a few statements and a
    /// result; it may return early.
    fn function(&mut self, index: usize) -> String {
        let result = self.any_type();
        let nparams = self.r(4) as usize;
        let params: Vec<T> = (0..nparams).map(|_| self.any_type()).collect();
        let name = format!("f{index}");
        let mut text = String::new();
        let mut list = Vec::new();
        let saved = std::mem::take(&mut self.vars);
        for (k, p) in params.iter().enumerate() {
            let pn = format!("p{k}");
            list.push(format!("{pn}: {}", p.name()));
            self.vars.push((pn, *p, false));
        }
        text.push_str(&format!(
            "fn {name}({}) -> {} {{\n",
            list.join(", "),
            result.name()
        ));
        let k = 1 + self.r(4);
        text.push_str(&self.block(1, 2, k));
        if self.r(3) == 0 {
            let cond = self.expr(T::Bool, 2);
            let early = self.expr(result, 2);
            text.push_str(&format!("    if {cond} {{ return {early} }}\n"));
        }
        let tail = self.expr(result, 3);
        text.push_str(&format!("    {tail}\n}}\n\n"));
        self.vars = saved;
        self.funcs.push((name, params, result));
        text
    }

    pub fn program(&mut self) -> String {
        let mut text = String::new();
        let n = 1 + self.r(4);
        for i in 0..n {
            text.push_str(&self.function(i as usize));
        }
        text.push_str("fn main() {\n");
        let k = 3 + self.r(6);
        text.push_str(&self.block(1, 3, k));
        // Call every function once, so each one is lowered.
        let funcs = self.funcs.clone();
        for (name, params, _) in funcs {
            let args: Vec<String> = params.iter().map(|p| self.expr(*p, 1)).collect();
            text.push_str(&format!(
                "    print(\"\\({}({}))\")\n",
                name,
                args.join(", ")
            ));
        }
        text.push_str("}\n");
        text
    }
}
