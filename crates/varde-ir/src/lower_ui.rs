// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Units that talk to the host (docs/milestones/v5.md): choosing the unit
//! to compile, host imports, handles, and apps with their views (D29, D30).

use super::*;
use crate::ir::Import;
use varde_rt::layout::{ARR_ELEMS, ARR_LEN, HEADER, STR_BYTES, STR_LEN};

use ValType::{I32, I64};

/// What a module is built from.
#[derive(Debug, Clone, Copy)]
pub(super) enum Target {
    /// `fn main` (no UI, no messages).
    Main(DeclId),
    /// An `app` or a `tjeneste`.
    Unit(DeclId, Kind),
}

/// The host functions code generation can call: name, parameters,
/// results (docs/tindr-api.md, api/*.vapi; a test keeps them in step).
pub const HOST: &[(&str, &[ValType], &[ValType])] = &[
    ("ui_begin", &[I32, I32], &[]),
    ("ui_node", &[I32, I32, I32, I32], &[]),
    ("ui_text", &[I32, I32, I32, I32], &[]),
    ("ui_hint", &[I32, I32, I32, I32], &[]),
    ("ui_prop", &[I32, I32, I32, I32], &[]),
    ("ui_on", &[I32, I32, I32, I32], &[]),
    ("ui_commit", &[I32], &[]),
    ("clock_now", &[I32], &[I64]),
    ("clock_monotonic", &[I32], &[I64]),
    ("clock_sleep", &[I32, I64], &[I32]),
    ("clock_sleep_blocking", &[I32, I64], &[]),
    ("dir_close", &[I32], &[]),
    ("file_close", &[I32], &[]),
    ("response_close", &[I32], &[]),
    ("gate_close", &[I32], &[]),
    ("files_dir", &[I32, I32, I32], &[I32]),
    ("dir_subdir", &[I32, I32, I32], &[I32]),
    ("response_status", &[I32], &[I32]),
    ("dir_open", &[I32, I32, I32], &[I32]),
    ("dir_create", &[I32, I32, I32], &[I32]),
    ("dir_remove", &[I32, I32, I32], &[I32]),
    ("file_read", &[I32, I32, I32, I64], &[I32]),
    ("file_read_now", &[I32, I32, I32, I64], &[I32]),
    ("file_size_now", &[I32], &[I64]),
    ("file_write", &[I32, I32, I32, I64], &[I32]),
    ("file_size", &[I32], &[I32]),
    ("net_get", &[I32, I32, I32], &[I32]),
    ("response_read", &[I32, I32, I32], &[I32]),
    ("gate_call", &[I32, I32, I32, I32, I32], &[I32]),
    ("gate_reply", &[I32, I32, I32, I32, I32], &[]),
];

/// The window of an app is handle 2 (D29).
pub const UI_HANDLE: i32 = 2;

impl<'a> Lowerer<'_, 'a> {
    /// The unit to build: `unit` by name, or the only one there is.
    pub(super) fn pick_target(&mut self, unit: Option<&str>) -> Result<Target, Diagnostic> {
        let nowhere = Span { start: 0, end: 0 };
        let user: Vec<(String, DeclId)> = {
            let mut v: Vec<(String, DeclId)> = self
                .env
                .globals
                .iter()
                .map(|(n, d)| (n.clone(), *d))
                .filter(|(_, d)| match self.env.decl(*d) {
                    Decl::Fn(f) => f.file == USER && f.owner.is_none(),
                    Decl::Type(t) => t.file == USER,
                    _ => false,
                })
                .collect();
            v.sort();
            v
        };
        let main = user
            .iter()
            .find(|(n, d)| n == "main" && self.env.fn_info(*d).is_some())
            .map(|(_, d)| *d);
        let units: Vec<(String, DeclId, Kind)> = user
            .iter()
            .filter_map(|(_, d)| match self.env.decl(*d) {
                Decl::Type(t) if matches!(t.kind, Kind::App | Kind::Service | Kind::Compiler) => {
                    Some((t.name.clone(), *d, t.kind))
                }
                _ => None,
            })
            // Aliases name the same declaration twice.
            .fold(Vec::new(), |mut acc: Vec<(String, DeclId, Kind)>, x| {
                if !acc.iter().any(|y| y.1 == x.1) {
                    acc.push(x);
                }
                acc
            });
        let _ = &units;
        if let Some(name) = unit {
            if name == "main" {
                return main
                    .map(Target::Main)
                    .ok_or_else(|| Diagnostic::new(nowhere, "no 'main' function"));
            }
            return units
                .iter()
                .find(|(n, _, _)| n == name)
                .map(|(_, d, k)| Target::Unit(*d, *k))
                .ok_or_else(|| {
                    Diagnostic::new(
                        nowhere,
                        format!("no app, service or compiler named '{name}'"),
                    )
                });
        }
        match (main, units.as_slice()) {
            (Some(m), _) => Ok(Target::Main(m)),
            (None, [(_, d, k)]) => Ok(Target::Unit(*d, *k)),
            (None, []) => Err(Diagnostic::new(
                nowhere,
                "no 'main' function; add: fn main() { }",
            )),
            (None, many) => {
                let names: Vec<&str> = many.iter().map(|(n, _, _)| n.as_str()).collect();
                Err(Diagnostic::new(
                    nowhere,
                    format!(
                        "this file has several units ({}); choose one with --unit",
                        names.join(", ")
                    ),
                ))
            }
        }
    }

    /// Index of the import for host function `name`, added on first use.
    pub(super) fn host(&mut self, name: &str) -> u32 {
        if let Some(i) = self.m.imports.iter().position(|i| i.name == name) {
            return i as u32;
        }
        let (n, params, results) = HOST
            .iter()
            .find(|(n, _, _)| *n == name)
            .unwrap_or_else(|| panic!("host function {name} is not in the table"));
        self.m.imports.push(Import {
            module: varde_rt::HOST_MODULE.into(),
            name: (*n).into(),
            params: params.to_vec(),
            results: results.to_vec(),
        });
        self.m.imports.len() as u32 - 1
    }

    fn call_host(&mut self, f: &mut Fx<'a>, name: &str) {
        let i = self.host(name);
        f.b.emit(Instr::CallImport(i));
    }

    // ----- handles -----

    /// Table index of the function that closes a host handle when its box
    /// is freed, or -1 for handle types with nothing to close.
    pub(super) fn handle_drop(&mut self, ty: TyId) -> i32 {
        let Ty::Named(d, _) = self.env.types.get(ty).clone() else {
            return -1;
        };
        let name = self.env.name_of(d);
        // A service is reached through a gate.
        let service = self.env.ty_info(d).is_some_and(|i| i.kind == Kind::Service);
        let close = match name.as_str() {
            "Dir" => "dir_close",
            "File" => "file_close",
            "Response" => "response_close",
            "Gate" => "gate_close",
            _ if service => "gate_close",
            _ => return -1,
        };
        if let Some(&i) = self.handle_drops.get(close) {
            return i;
        }
        let import = self.host(close);
        let mut b = FuncBuilder::new(&[I32], &[]);
        b.get(0);
        b.load(Mem::I32, HEADER);
        b.emit(Instr::CallImport(import));
        let id = self.m.add_func(b.finish("close_handle", None));
        let i = self.m.table_index(id) as i32;
        self.handle_drops.insert(close, i);
        i
    }

    /// Turns the handle number on the stack into an owned handle value: a
    /// box that closes the host's end when the last reference goes.
    pub(super) fn new_handle(&mut self, f: &mut Fx<'a>, ty: TyId) {
        let n = f.b.local(I32);
        f.b.set(n);
        let drop = self.handle_drop(ty);
        let p = f.b.local(I32);
        f.b.i32(SLOT as i32);
        f.b.i32(drop);
        f.b.call(self.rt.alloc);
        f.b.tee(p);
        f.b.get(n);
        f.b.store(Mem::I32, HEADER);
        f.b.get(p);
    }

    /// Library methods on handles that map straight onto host calls.
    /// `self` (an owned handle box) and the arguments are on the stack.
    /// Returns false for methods this does not know.
    pub(super) fn host_builtin(
        &mut self,
        f: &mut Fx<'a>,
        owner: &str,
        name: &str,
        ret: TyId,
    ) -> bool {
        // Takes the handle box off the stack: its number, then the box is
        // released (the callee does not keep it).
        let text_call = |this: &mut Self, f: &mut Fx<'a>, import: &str, result: ValType| {
            let s = f.b.local(I32);
            f.b.set(s);
            let h = f.b.local(I32);
            f.b.set(h);
            f.b.get(h);
            f.b.load(Mem::I32, HEADER);
            f.b.get(s);
            f.b.i32(STR_BYTES as i32);
            f.b.op(Op::I32Add);
            f.b.get(s);
            f.b.load(Mem::I32, STR_LEN);
            this.call_host(f, import);
            let r = f.b.local(result);
            f.b.set(r);
            f.b.get(s);
            f.b.call(this.rt.release);
            f.b.get(h);
            f.b.call(this.rt.release);
            r
        };
        match (owner, name) {
            ("Log", "skriv") => {
                let s = f.b.local(I32);
                f.b.set(s);
                let h = f.b.local(I32);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(s);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(s);
                f.b.load(Mem::I32, STR_LEN);
                f.b.emit(Instr::CallImport(self.rt.log_write));
                f.b.get(s);
                f.b.call(self.rt.release);
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("Clock", "nå") => {
                let h = f.b.local(I32);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                self.call_host(f, "clock_now");
                let ms = f.b.local(I64);
                f.b.set(ms);
                f.b.get(h);
                f.b.call(self.rt.release);
                let slots = self.slots(ret).unwrap_or_default();
                self.alloc_instance(f, ret, &slots, vec![Some(ms)]);
            }
            ("Files", "mappe") | ("Dir", "mappe") => {
                let import = if owner == "Files" {
                    "files_dir"
                } else {
                    "dir_subdir"
                };
                let r = text_call(self, f, import, I32);
                f.b.get(r);
                self.new_handle(f, ret);
            }
            ("Response", "status") => {
                let h = f.b.local(I32);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                self.call_host(f, "response_status");
                f.b.op(Op::I64ExtendI32S);
                let r = f.b.local(I64);
                f.b.set(r);
                f.b.get(h);
                f.b.call(self.rt.release);
                f.b.get(r);
            }
            // `await klokke.vent(ms)`: an operation the host answers later.
            ("Clock", "vent") => {
                let ms = f.b.local(I64);
                f.b.set(ms);
                let h = f.b.local(I32);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(ms);
                self.call_host(f, "clock_sleep");
                self.host_task(f);
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            // `klokke.sov(ms)` in a service: the host returns when the time is up.
            ("Clock", "sov") => {
                let ms = f.b.local(I64);
                f.b.set(ms);
                let h = f.b.local(I32);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(ms);
                self.call_host(f, "clock_sleep_blocking");
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            // Files and the network: each starts an operation the host
            // answers later. A string or buffer the host uses stays alive
            // in the task until it is done.
            ("Dir", "åpne" | "opprett" | "fjern") => {
                let import = match name {
                    "åpne" => "dir_open",
                    "opprett" => "dir_create",
                    _ => "dir_remove",
                };
                let (s, h) = (f.b.local(I32), f.b.local(I32));
                f.b.set(s);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(s);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(s);
                f.b.load(Mem::I32, STR_LEN);
                self.call_host(f, import);
                self.host_task_with(f, Some(s));
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("Net", "hent") => {
                let (s, h) = (f.b.local(I32), f.b.local(I32));
                f.b.set(s);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(s);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(s);
                f.b.load(Mem::I32, STR_LEN);
                self.call_host(f, "net_get");
                self.host_task_with(f, Some(s));
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("File", "størrelse") => {
                let h = f.b.local(I32);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                self.call_host(f, "file_size");
                self.host_task_with(f, None);
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("File", "skriv") => {
                let (s, h) = (f.b.local(I32), f.b.local(I32));
                f.b.set(s);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(s);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(s);
                f.b.load(Mem::I32, STR_LEN);
                f.b.i64(0);
                self.call_host(f, "file_write");
                self.host_task_with(f, Some(s));
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("File", "skrivBytes") => {
                // Pack the list into a contiguous buffer the host can write.
                let (a, h) = (f.b.local(I32), f.b.local(I32));
                f.b.set(a);
                f.b.set(h);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(a);
                f.b.call(self.rt.bytes_pack);
                let buf = f.b.local(I32);
                f.b.set(buf);
                f.b.get(buf);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(a);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.i64(0);
                self.call_host(f, "file_write");
                self.host_task_with(f, Some(buf));
                f.b.get(a);
                f.b.call(self.rt.release);
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("File", "lesBytes") => {
                // Read into a temporary string block; await turns it into an
                // array once the host has said how many bytes it wrote.
                let (n, off, h) = (f.b.local(I64), f.b.local(I64), f.b.local(I32));
                f.b.set(n);
                f.b.set(off);
                f.b.set(h);
                let n32 = f.b.local(I32);
                f.b.get(n);
                f.b.i64(0);
                f.b.op(Op::I64LtS);
                f.b.get(n);
                f.b.i64(0x7fff_ffff);
                f.b.op(Op::I64GtS);
                f.b.op(Op::I32Or);
                f.b.if_(|b| b.trap());
                f.b.get(n);
                f.b.op(Op::I32WrapI64);
                f.b.set(n32);
                let buf = f.b.local(I32);
                f.b.get(n32);
                f.b.call(self.rt.str_new);
                f.b.set(buf);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(buf);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(n32);
                f.b.get(off);
                self.call_host(f, "file_read");
                self.host_task_with(f, Some(buf));
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            ("File", "lesDel") | ("Response", "lesDel") => {
                // Reads up to `antall` bytes into a new string.
                let file = owner == "File";
                let (n, off, h) = (f.b.local(I64), f.b.local(I64), f.b.local(I32));
                f.b.set(n);
                if file {
                    f.b.set(off);
                }
                f.b.set(h);
                let n32 = f.b.local(I32);
                f.b.get(n);
                f.b.i64(0);
                f.b.op(Op::I64LtS);
                f.b.get(n);
                f.b.i64(0x7fff_ffff);
                f.b.op(Op::I64GtS);
                f.b.op(Op::I32Or);
                f.b.if_(|b| b.trap());
                f.b.get(n);
                f.b.op(Op::I32WrapI64);
                f.b.set(n32);
                let buf = f.b.local(I32);
                f.b.get(n32);
                f.b.call(self.rt.str_new);
                f.b.set(buf);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.get(buf);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(n32);
                if file {
                    f.b.get(off);
                    self.call_host(f, "file_read");
                } else {
                    self.call_host(f, "response_read");
                }
                self.host_task_with(f, Some(buf));
                f.b.get(h);
                f.b.call(self.rt.release);
            }
            // `fil.lesAltNå()` in a service: the blocking form (D34).
            ("File", "lesAltNå") => {
                let h = f.b.local(I32);
                f.b.set(h);
                let hn = f.b.local(I32);
                f.b.get(h);
                f.b.load(Mem::I32, HEADER);
                f.b.set(hn);
                f.b.get(h);
                f.b.call(self.rt.release);
                let n = f.b.local(I64);
                f.b.get(hn);
                self.call_host(f, "file_size_now");
                f.b.set(n);
                self.blocking_error_wide(f, n);
                let buf = f.b.local(I32);
                f.b.get(n);
                f.b.op(Op::I32WrapI64);
                f.b.call(self.rt.str_new);
                f.b.set(buf);
                let r = f.b.local(I32);
                f.b.get(hn);
                f.b.get(buf);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(n);
                f.b.op(Op::I32WrapI64);
                f.b.i64(0);
                self.call_host(f, "file_read_now");
                f.b.set(r);
                self.blocking_error(f, r, Some(buf));
                // Fewer bytes than the file size is possible; the text is
                // as long as what the host actually wrote.
                f.b.get(buf);
                f.b.get(r);
                f.b.store(Mem::I32, STR_LEN);
                f.b.get(buf);
            }
            // The task itself is what `await` waits for.
            ("Task", "verdi") => {}
            ("Tidspunkt", "timer") => {
                // Hours of the day, UTC.
                let ms = f.b.local(I64);
                self.time_field(f, ms);
                f.b.get(ms);
                f.b.i64(3_600_000);
                f.b.op(Op::I64DivS);
                f.b.i64(24);
                f.b.op(Op::I64RemS);
            }
            ("Tidspunkt", "dato") => self.date_text(f),
            _ => return false,
        }
        true
    }

    /// Turns the operation id on the stack into a task the host will
    /// complete (through `resume`); leaves the task.
    fn host_task(&mut self, f: &mut Fx<'a>) {
        self.host_task_with(f, None);
    }

    /// `host_task`, with a string or buffer (owned, in a local) the host
    /// works on: the task takes it over and frees it when it is freed.
    fn host_task_with(&mut self, f: &mut Fx<'a>, keep: Option<u32>) {
        let rt = self.async_rt();
        let op = f.b.local(I32);
        f.b.set(op);
        let t = f.b.local(I32);
        f.b.i32(-1);
        match keep {
            Some(l) => f.b.get(l),
            None => f.b.i32(0),
        }
        f.b.call(rt.task_new);
        f.b.set(t);
        f.b.get(t);
        f.b.get(op);
        f.b.call(rt.op_register);
        f.b.get(t);
    }

    /// The error path of a blocking host call that gave `r` (an `i32`): a
    /// negative result is a status code (`-status`), and throws the same
    /// `VertsFeil` the async form would. `drop` is freed first.
    fn blocking_error(&mut self, f: &mut Fx<'a>, r: u32, drop: Option<u32>) {
        let host_error = self.host_error_fn();
        let err = self.err;
        f.b.get(r);
        f.b.i32(0);
        f.b.op(Op::I32LtS);
        f.b.open();
        if let Some(l) = drop {
            f.b.get(l);
            f.b.call(self.rt.release);
        }
        f.b.i32(0);
        f.b.get(r);
        f.b.op(Op::I32Sub);
        f.b.call(host_error);
        f.b.global_set(err);
        self.propagate(f);
        f.b.emit(Instr::Unreachable);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
    }

    /// `blocking_error` for a result that came as an `i64`.
    fn blocking_error_wide(&mut self, f: &mut Fx<'a>, n: u32) {
        let host_error = self.host_error_fn();
        let err = self.err;
        f.b.get(n);
        f.b.i64(0);
        f.b.op(Op::I64LtS);
        f.b.open();
        f.b.i32(0);
        f.b.get(n);
        f.b.op(Op::I32WrapI64);
        f.b.op(Op::I32Sub);
        f.b.call(host_error);
        f.b.global_set(err);
        self.propagate(f);
        f.b.emit(Instr::Unreachable);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
    }

    /// The milliseconds in the `Tidspunkt` on the stack (consumed), floored
    /// to a whole number of hours since the epoch, into local `ms`.
    fn time_field(&mut self, f: &mut Fx<'a>, ms: u32) {
        let t = f.b.local(I32);
        f.b.set(t);
        f.b.get(t);
        f.b.load(Mem::I64, HEADER);
        f.b.set(ms);
        f.b.get(t);
        f.b.call(self.rt.release);
        // Euclidean: a time before 1970 still has a positive hour of day.
        f.b.get(ms);
        f.b.i64(86_400_000);
        f.b.op(Op::I64RemS);
        f.b.i64(86_400_000);
        f.b.op(Op::I64Add);
        f.b.i64(86_400_000);
        f.b.op(Op::I64RemS);
        f.b.get(ms);
        f.b.i64(86_400_000);
        f.b.op(Op::I64DivS);
        f.b.i64(86_400_000);
        f.b.op(Op::I64Mul);
        f.b.op(Op::I64Add);
        f.b.set(ms);
    }

    /// `Tidspunkt.dato`: "YYYY-MM-DD" (UTC, years 1000 and later), from
    /// the day count by the proleptic Gregorian calendar.
    fn date_text(&mut self, f: &mut Fx<'a>) {
        let t = f.b.local(I32);
        f.b.set(t);
        f.b.get(t);
        f.b.load(Mem::I64, HEADER);
        let ms = f.b.local(I64);
        f.b.set(ms);
        f.b.get(t);
        f.b.call(self.rt.release);
        let l = |f: &mut Fx<'a>| f.b.local(I64);
        let (z, era, doe, yoe, doy, mp, d, m, y) =
            (l(f), l(f), l(f), l(f), l(f), l(f), l(f), l(f), l(f));
        let floor_div = |f: &mut Fx<'a>, a: u32, by: i64| {
            // floor(a / by) for any sign.
            f.b.get(a);
            f.b.get(a);
            f.b.i64(0);
            f.b.op(Op::I64LtS);
            f.b.op(Op::I64ExtendI32U);
            f.b.i64(by - 1);
            f.b.op(Op::I64Mul);
            f.b.op(Op::I64Sub);
            f.b.i64(by);
            f.b.op(Op::I64DivS);
        };
        // z = days since 1970 + 719468
        let days = f.b.local(I64);
        floor_div(f, ms, 86_400_000);
        f.b.set(days);
        f.b.get(days);
        f.b.i64(719_468);
        f.b.op(Op::I64Add);
        f.b.set(z);
        floor_div(f, z, 146_097);
        f.b.set(era);
        let arith = |f: &mut Fx<'a>, dst: u32, ops: &[(&str, i64)], start: u32| {
            // dst = start (op const)...: tiny helper for left-to-right chains.
            f.b.get(start);
            for (op, c) in ops {
                f.b.i64(*c);
                f.b.op(match *op {
                    "+" => Op::I64Add,
                    "-" => Op::I64Sub,
                    "*" => Op::I64Mul,
                    _ => Op::I64DivS,
                });
            }
            f.b.set(dst);
        };
        // doe = z - era * 146097
        f.b.get(z);
        f.b.get(era);
        f.b.i64(146_097);
        f.b.op(Op::I64Mul);
        f.b.op(Op::I64Sub);
        f.b.set(doe);
        // yoe = (doe - doe/1460 + doe/36524 - doe/146096) / 365
        f.b.get(doe);
        f.b.get(doe);
        f.b.i64(1460);
        f.b.op(Op::I64DivS);
        f.b.op(Op::I64Sub);
        f.b.get(doe);
        f.b.i64(36_524);
        f.b.op(Op::I64DivS);
        f.b.op(Op::I64Add);
        f.b.get(doe);
        f.b.i64(146_096);
        f.b.op(Op::I64DivS);
        f.b.op(Op::I64Sub);
        f.b.i64(365);
        f.b.op(Op::I64DivS);
        f.b.set(yoe);
        // doy = doe - (365*yoe + yoe/4 - yoe/100)
        f.b.get(doe);
        f.b.get(yoe);
        f.b.i64(365);
        f.b.op(Op::I64Mul);
        f.b.get(yoe);
        f.b.i64(4);
        f.b.op(Op::I64DivS);
        f.b.op(Op::I64Add);
        f.b.get(yoe);
        f.b.i64(100);
        f.b.op(Op::I64DivS);
        f.b.op(Op::I64Sub);
        f.b.op(Op::I64Sub);
        f.b.set(doy);
        // mp = (5*doy + 2) / 153
        arith(f, mp, &[("*", 5), ("+", 2), ("/", 153)], doy);
        // d = doy - (153*mp + 2)/5 + 1
        f.b.get(doy);
        f.b.get(mp);
        f.b.i64(153);
        f.b.op(Op::I64Mul);
        f.b.i64(2);
        f.b.op(Op::I64Add);
        f.b.i64(5);
        f.b.op(Op::I64DivS);
        f.b.op(Op::I64Sub);
        f.b.i64(1);
        f.b.op(Op::I64Add);
        f.b.set(d);
        // m = mp < 10 ? mp + 3 : mp - 9
        f.b.get(mp);
        f.b.i64(3);
        f.b.op(Op::I64Add);
        f.b.get(mp);
        f.b.i64(9);
        f.b.op(Op::I64Sub);
        f.b.get(mp);
        f.b.i64(10);
        f.b.op(Op::I64LtS);
        f.b.emit(Instr::Select);
        f.b.set(m);
        // y = yoe + era * 400 + (m <= 2)
        f.b.get(yoe);
        f.b.get(era);
        f.b.i64(400);
        f.b.op(Op::I64Mul);
        f.b.op(Op::I64Add);
        f.b.get(m);
        f.b.i64(2);
        f.b.op(Op::I64LeS);
        f.b.op(Op::I64ExtendI32U);
        f.b.op(Op::I64Add);
        f.b.set(y);
        // YYYYMMDD as a number, then cut into parts.
        f.b.get(y);
        f.b.i64(10_000);
        f.b.op(Op::I64Mul);
        f.b.get(m);
        f.b.i64(100);
        f.b.op(Op::I64Mul);
        f.b.op(Op::I64Add);
        f.b.get(d);
        f.b.op(Op::I64Add);
        f.b.call(self.rt.int_to_str);
        let digits = f.b.local(I32);
        f.b.set(digits);
        let dash = self.string_literal("-");
        let acc = f.b.local(I32);
        f.b.get(digits);
        f.b.i32(0);
        f.b.i32(4);
        f.b.call(self.rt.str_sub);
        f.b.set(acc);
        for start in [4, 6] {
            f.b.i32(dash as i32);
            self.concat_into(f, acc);
            f.b.get(digits);
            f.b.i32(start);
            f.b.i32(2);
            f.b.call(self.rt.str_sub);
            self.concat_into(f, acc);
        }
        f.b.get(digits);
        f.b.call(self.rt.release);
        f.b.get(acc);
    }

    // ----- apps -----

    /// A new instance of an app or component with every field at its
    /// default and the handles `uses` asks for (numbered from
    /// `first_handle`). Returns the local holding it (owned).
    pub(super) fn unit_instance(&mut self, f: &mut Fx<'a>, ty: TyId, first_handle: i32) -> u32 {
        let slots = self.slots(ty).unwrap_or_default();
        let (file, fields) = match self.env.types.get(ty).clone() {
            Ty::Named(d, _) => {
                let i = self.env.ty_info(d).expect("unit");
                (i.file, i.fields.len())
            }
            _ => (f.file, 0),
        };
        let mut values = Vec::new();
        for (i, slot) in slots.iter().enumerate() {
            if i < fields {
                match slot.init {
                    Some(init) => {
                        let t = self.foreign(f, file, HashMap::new(), init);
                        self.coerce(f, t, slot.ty, init.span);
                    }
                    None => self.zero(f, slot.ty),
                }
            } else {
                f.b.i32(first_handle + (i - fields) as i32);
                self.new_handle(f, slot.ty);
            }
            let l = self.stash(f, slot.repr, false);
            values.push(l);
        }
        self.alloc_instance(f, ty, &slots, values);
        let inst = f.b.local(I32);
        f.b.set(inst);
        inst
    }

    /// Builds the exports of an app module: `start`, `ui_event`, `alloc`.
    pub(super) fn app_entry(&mut self, decl: DeclId) -> Result<(), Diagnostic> {
        let ty = self.env.types.intern(Ty::Named(decl, vec![]));
        let int = |name: &str| crate::ir::Global {
            name: name.into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        };
        let app = self.m.add_global(int("app"));
        let dirty = self.m.add_global(int("dirty"));
        let cbs = self.m.add_global(int("callbacks"));
        let generation = self.m.add_global(int("generation"));
        self.dirty = Some(dirty);
        self.cbs = Some(cbs);
        self.generation = Some(generation);
        let views: Vec<&'a Block> = self
            .env
            .ty_info(decl)
            .map(|i| i.views.clone())
            .unwrap_or_default();
        let art = self.async_rt();

        // render(): the whole tree, from the app's state.
        let render = self.m.add_func(Func {
            name: "render".into(),
            params: vec![],
            results: vec![],
            locals: vec![],
            body: vec![],
            export: None,
        });
        let mut f = Self::scratch(&[], &[]);
        f.owner = Some(decl);
        let inst = f.b.local(I32);
        f.b.global_get(app);
        f.b.set(inst);
        f.self_var = Some(Var {
            local: inst,
            ty,
            repr: Repr::Ptr,
        });
        f.b.i32(0);
        f.b.global_set(dirty);
        // A new picture. The number is 32-bit, so it only wraps after more
        // than two billion renders; a stale number never becomes valid by
        // wrapping in practice (V8.5).
        f.b.global_get(generation);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.global_set(generation);
        f.b.i32(UI_HANDLE);
        f.b.global_get(generation);
        self.call_host(&mut f, "ui_begin");
        // A new table of event handlers for this picture.
        f.b.global_get(cbs);
        f.b.call(self.rt.release);
        f.b.i32(4);
        let drop = self.m.table_index(self.rt.arr_ptr_drop) as i32;
        f.b.i32(drop);
        f.b.call(self.rt.arr_alloc);
        f.b.global_set(cbs);
        let (parent, count) = (f.b.local(I32), f.b.local(I32));
        f.b.i32(0);
        f.b.set(parent);
        f.b.i32(0);
        f.b.set(count);
        f.view = Some(ViewState { parent, count });
        for block in views {
            self.block_stmts(&mut f, block);
            if self.failed.is_some() {
                break;
            }
        }
        f.view = None;
        f.b.i32(UI_HANDLE);
        self.call_host(&mut f, "ui_commit");
        // The host calls `render` after a hot reload: it draws again from the
        // state that survived, without running the app's initialisation.
        let mut built = f.b.finish("render", None);
        built.export = Some(varde_rt::RENDER.to_string());
        *self.m.func_mut(render) = built;

        // start(): make the app, draw the first picture.
        let mut f = Self::scratch(&[], &[]);
        f.owner = Some(decl);
        let inst = self.unit_instance(&mut f, ty, UI_HANDLE + 1);
        f.b.get(inst);
        f.b.global_set(app);
        f.b.call(render);
        f.b.call(art.run);
        f.b.global_get(dirty);
        f.b.if_(|b| b.call(render));
        let start = self.m.add_func(f.b.finish("start", Some("start")));
        let _ = start;

        // resume(op, status, value): the host answers an operation.
        let mut b = FuncBuilder::new(&[I32, I32, I64], &[]);
        b.get(0);
        b.get(1);
        b.get(2);
        b.call(art.complete_op);
        b.call(art.run);
        b.global_get(dirty);
        b.if_(|b| b.call(render));
        self.m.add_func(b.finish("resume", Some("resume")));

        // alloc(len): room for event data; the host writes it at the address.
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        b.get(0);
        b.i32(-1);
        b.call(self.rt.alloc);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        self.m.add_func(b.finish("alloc", Some("alloc")));

        // ui_event(callback, ptr, len): run the handler, redraw if state changed.
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[]);
        let (idx, kind, c, s, task) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        b.get(0);
        b.i32(2);
        b.op(Op::I32ShrU);
        b.set(idx);
        b.get(0);
        b.i32(3);
        b.op(Op::I32And);
        b.set(kind);
        // A stale event (older picture, or an index that is not there):
        // ignore, never run a handler the host did not mean.
        b.get(idx);
        b.global_get(cbs);
        b.load(Mem::I32, ARR_LEN);
        b.op(Op::I32LtU);
        b.get(1);
        b.global_get(self.generation.expect("inside an app"));
        b.op(Op::I32Eq);
        b.op(Op::I32And);
        b.if_(|b| {
            b.global_get(cbs);
            b.get(idx);
            b.i32(8);
            b.op(Op::I32Mul);
            b.op(Op::I32Add);
            b.load(Mem::I32, ARR_ELEMS);
            b.set(c);
            // The closure must outlive a redraw it causes.
            b.get(c);
            b.call(self.rt.retain);
            b.get(kind);
            b.i32(1);
            b.op(Op::I32Eq);
            b.if_(|b| {
                // The handler is an async closure: it gives a task to run.
                b.get(c);
                b.get(c);
                b.load(Mem::I32, HEADER);
                b.emit(Instr::CallIndirect {
                    params: vec![I32],
                    results: vec![I32],
                });
                b.tee(task);
                b.call(art.enqueue_root);
                b.get(task);
                b.call(self.rt.release);
            });
            b.get(kind);
            b.i32(2);
            b.op(Op::I32Eq);
            b.if_(|b| {
                // The new text of a field, copied out of the host's buffer.
                b.get(3);
                b.call(self.rt.str_new);
                b.tee(s);
                b.i32(STR_BYTES as i32);
                b.op(Op::I32Add);
                b.get(2);
                b.get(3);
                b.emit(Instr::MemoryCopy);
                b.get(s);
                b.get(c);
                b.get(c);
                b.load(Mem::I32, HEADER);
                b.emit(Instr::CallIndirect {
                    params: vec![I32, I32],
                    results: vec![I32],
                });
                b.tee(task);
                b.call(art.enqueue_root);
                b.get(task);
                b.call(self.rt.release);
            });
            b.get(c);
            b.call(self.rt.release);
        });
        // Event data came from `alloc`: give it back.
        b.get(2);
        b.if_(|b| {
            b.get(2);
            b.i32(HEADER as i32);
            b.op(Op::I32Sub);
            b.call(self.rt.release);
        });
        b.call(art.run);
        b.global_get(dirty);
        b.if_(|b| b.call(render));
        self.m.add_func(b.finish("ui_event", Some("ui_event")));
        Ok(())
    }

    // ----- views -----

    /// Whether a type is something a `vis` block builds.
    pub(super) fn is_view_ty(&self, ty: TyId) -> bool {
        match self.env.types.get(ty) {
            Ty::Named(d, _) => match self.env.ty_info(*d) {
                Some(i) => {
                    i.kind == Kind::Component
                        || matches!(
                            i.name.as_str(),
                            "Kolonne"
                                | "Rekke"
                                | "Tekst"
                                | "Knapp"
                                | "Tekstfelt"
                                | "Avkrysning"
                                | "Pyntet"
                                | "Innhold"
                        )
                }
                None => false,
            },
            _ => false,
        }
    }

    /// A view expression in a `vis` block: emits its nodes and returns the
    /// type `Void`, or `None` if `e` is not one.
    pub(super) fn view_expr(&mut self, f: &mut Fx<'a>, e: &'a Expr) -> Option<TyId> {
        self.emit_view(f, e).map(|_| Types::VOID)
    }

    /// Emits the nodes of view expression `e`; returns the local holding
    /// the id of its root node.
    fn emit_view(&mut self, f: &mut Fx<'a>, e: &'a Expr) -> Option<u32> {
        match &e.kind {
            ExprKind::Paren(inner) => self.emit_view(f, inner),
            ExprKind::Call {
                callee,
                args,
                trailing,
            } => {
                let res = self
                    .env
                    .resolved
                    .get(&(f.file, e.span.start, e.span.end))
                    .cloned();
                match res {
                    Some(Res::Construct(t)) => {
                        let t = self.concrete(t, &f.subst);
                        self.emit_construct(f, e, t, args, trailing.as_deref())
                    }
                    Some(Res::Fn { id, .. }) => {
                        // `.stil(.dempet)` and `.utfylling(.l)` on a view.
                        let info = self.env.fn_info(id)?;
                        let ExprKind::Member(base, _) = &callee.kind else {
                            return None;
                        };
                        let prop = match info.name.as_str() {
                            "stil" => 2,
                            "utfylling" => 3,
                            _ => return None,
                        };
                        let owner = info.owner.map(|o| self.env.name_of(o)).unwrap_or_default();
                        if !matches!(owner.as_str(), "Visning" | "Pyntet") {
                            return None;
                        }
                        let id_local = self.emit_view(f, base)?;
                        let arg = args.first()?;
                        let t = self.expr(f, &arg.value);
                        let _ = t;
                        let v = f.b.local(I32);
                        f.b.set(v);
                        self.ui_call(
                            f,
                            "ui_prop",
                            &[id_local],
                            &[Arg4::Const(prop), Arg4::Local(v)],
                        );
                        Some(id_local)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// `ui_xxx(ui, locals..., args...)` with the window handle first.
    fn ui_call(&mut self, f: &mut Fx<'a>, name: &str, ids: &[u32], rest: &[Arg4]) {
        f.b.i32(UI_HANDLE);
        for l in ids {
            f.b.get(*l);
        }
        for a in rest {
            match a {
                Arg4::Const(c) => f.b.i32(*c),
                Arg4::Local(l) => f.b.get(*l),
            }
        }
        self.call_host(f, name);
    }

    /// A new node of `kind` under the current parent; returns the local
    /// holding its id.
    fn new_node(&mut self, f: &mut Fx<'a>, kind: i32) -> u32 {
        let vs = f.view.expect("inside a vis block");
        let id = f.b.local(I32);
        // id = parent * 31 + position + 1: the same place gives the same id.
        f.b.get(vs.parent);
        f.b.i32(31);
        f.b.op(Op::I32Mul);
        f.b.get(vs.count);
        f.b.op(Op::I32Add);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.set(id);
        f.b.get(vs.count);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.set(vs.count);
        self.ui_call(f, "ui_node", &[id, vs.parent], &[Arg4::Const(kind)]);
        id
    }

    /// Text for the node: `ui_text` or `ui_hint` from the owned string on
    /// the stack.
    fn node_text(&mut self, f: &mut Fx<'a>, call: &str, id: u32) {
        let s = f.b.local(I32);
        f.b.set(s);
        f.b.i32(UI_HANDLE);
        f.b.get(id);
        f.b.get(s);
        f.b.i32(STR_BYTES as i32);
        f.b.op(Op::I32Add);
        f.b.get(s);
        f.b.load(Mem::I32, STR_LEN);
        self.call_host(f, call);
        f.b.get(s);
        f.b.call(self.rt.release);
    }

    /// Registers the closure on the stack as the handler of `event` on
    /// node `id`.
    fn node_handler(&mut self, f: &mut Fx<'a>, id: u32, event: i32) {
        let cbs = self.cbs.expect("inside an app");
        let c = f.b.local(I32);
        f.b.set(c);
        let a = f.b.local(I32);
        f.b.global_get(cbs);
        f.b.set(a);
        // Any pointer type will do for the element.
        let ptr_ty = Types::prim(Prim::String);
        self.arr_push(f, a, c, ptr_ty);
        f.b.get(a);
        f.b.global_set(cbs);
        let number = f.b.local(I32);
        // callback = index * 4 + event. The picture is a separate argument
        // to the host (V8.5), so the index does not compete with it for
        // bits: the generation is a full i32.
        f.b.get(a);
        f.b.load(Mem::I32, ARR_LEN);
        f.b.i32(1);
        f.b.op(Op::I32Sub);
        f.b.i32(4);
        f.b.op(Op::I32Mul);
        f.b.i32(event);
        f.b.op(Op::I32Add);
        f.b.set(number);
        self.ui_call(
            f,
            "ui_on",
            &[id],
            &[Arg4::Const(event), Arg4::Local(number)],
        );
    }

    /// The closure for an event: a trailing closure, or the argument
    /// named `label`.
    fn event_closure(
        &mut self,
        f: &mut Fx<'a>,
        trailing: Option<&'a Closure>,
        given: Option<&'a Arg>,
        params: Vec<TyId>,
    ) -> bool {
        let fn_ty = self.env.types.func(varde_types::ty::FnTy {
            params,
            ret: Types::VOID,
            is_async: true,
            blocking: false,
            throws: false,
        });
        // Mark exactly the closures evaluated for this handler (D68).
        self.handler_count += 1;
        let done = match (given, trailing) {
            (Some(a), _) => {
                let t = self.expr(f, &a.value);
                self.coerce(f, t, fn_ty, a.value.span);
                true
            }
            (None, Some(c)) => {
                self.closure(f, c, fn_ty);
                true
            }
            (None, None) => false,
        };
        self.handler_count -= 1;
        done
    }

    /// Children in a trailing view block, under node `id`.
    fn emit_children(&mut self, f: &mut Fx<'a>, id: u32, body: &'a Block) {
        let saved = f.view;
        let count = f.b.local(I32);
        f.b.i32(0);
        f.b.set(count);
        f.view = Some(ViewState { parent: id, count });
        self.block_stmts(f, body);
        f.view = saved;
    }

    fn emit_construct(
        &mut self,
        f: &mut Fx<'a>,
        e: &'a Expr,
        ty: TyId,
        args: &'a [Arg],
        trailing: Option<&'a Closure>,
    ) -> Option<u32> {
        let Ty::Named(d, _) = self.env.types.get(ty).clone() else {
            return None;
        };
        let info = self.env.ty_info(d)?.clone();
        if info.kind == Kind::Component {
            return Some(self.emit_component(f, e, ty, args, trailing));
        }
        let names: Vec<&str> = info.fields.iter().map(|x| x.name.as_str()).collect();
        let given = match_args(&names, args);
        let arg = |name: &str| -> Option<&'a Arg> {
            names.iter().position(|n| *n == name).and_then(|i| given[i])
        };
        let string = self_string();
        match info.name.as_str() {
            "Kolonne" | "Rekke" => {
                let kind = if info.name == "Kolonne" { 1 } else { 2 };
                let id = self.new_node(f, kind);
                if let Some(a) = arg("avstand") {
                    let t = self.expr(f, &a.value);
                    let _ = t;
                    let v = f.b.local(I32);
                    f.b.set(v);
                    self.ui_call(f, "ui_prop", &[id], &[Arg4::Const(1), Arg4::Local(v)]);
                }
                if let Some(c) = trailing {
                    self.emit_children(f, id, &c.body);
                }
                Some(id)
            }
            "Tekst" => {
                let id = self.new_node(f, 3);
                let a = arg("tekst")?;
                let t = self.expr(f, &a.value);
                self.coerce(f, t, string, a.value.span);
                self.node_text(f, "ui_text", id);
                Some(id)
            }
            "Knapp" => {
                let id = self.new_node(f, 4);
                let a = arg("tittel")?;
                let t = self.expr(f, &a.value);
                self.coerce(f, t, string, a.value.span);
                self.node_text(f, "ui_text", id);
                if self.event_closure(f, trailing, arg("handling"), vec![]) {
                    self.node_handler(f, id, 1);
                }
                Some(id)
            }
            "Tekstfelt" => {
                let id = self.new_node(f, 5);
                let a = arg("verdi")?;
                let t = self.expr(f, &a.value);
                self.coerce(f, t, string, a.value.span);
                self.node_text(f, "ui_text", id);
                if let Some(h) = arg("hint") {
                    let t = self.expr(f, &h.value);
                    self.coerce(f, t, string, h.value.span);
                    self.node_text(f, "ui_hint", id);
                }
                if self.event_closure(f, trailing, arg("vedEndring"), vec![string]) {
                    self.node_handler(f, id, 2);
                }
                Some(id)
            }
            "Avkrysning" => {
                let id = self.new_node(f, 6);
                let a = arg("på")?;
                let t = self.expr(f, &a.value);
                let _ = t;
                let v = f.b.local(I32);
                f.b.set(v);
                self.ui_call(f, "ui_prop", &[id], &[Arg4::Const(4), Arg4::Local(v)]);
                if self.event_closure(f, trailing, arg("vedTrykk"), vec![]) {
                    self.node_handler(f, id, 1);
                }
                Some(id)
            }
            _ => None,
        }
    }

    /// A component in a `vis` block: make its instance from the arguments,
    /// then draw its own `vis` blocks under the current parent.
    fn emit_component(
        &mut self,
        f: &mut Fx<'a>,
        e: &'a Expr,
        ty: TyId,
        args: &'a [Arg],
        trailing: Option<&'a Closure>,
    ) -> u32 {
        f.trailing = trailing;
        self.construct(f, ty, args, e.span);
        let inst = f.b.local(I32);
        f.b.set(inst);
        let Ty::Named(d, _) = self.env.types.get(ty).clone() else {
            return inst;
        };
        let (file, views) = {
            let i = self.env.ty_info(d).expect("component");
            (i.file, i.views.clone())
        };
        // The component sees its own parameters and fields, not the
        // caller's locals.
        let scopes = std::mem::replace(&mut f.scopes, vec![Scope::default()]);
        let loops = std::mem::take(&mut f.loops);
        let subst = std::mem::take(&mut f.subst);
        let old_file = std::mem::replace(&mut f.file, file);
        let old_self = f.self_var.replace(Var {
            local: inst,
            ty,
            repr: Repr::Ptr,
        });
        let old_owner = f.owner.replace(d);
        let first = f.b.local(I32);
        f.b.get(f.view.map_or(first, |v| v.count));
        f.b.set(first);
        for block in views {
            self.block_stmts(f, block);
        }
        f.owner = old_owner;
        f.self_var = old_self;
        f.file = old_file;
        f.subst = subst;
        f.loops = loops;
        f.scopes = scopes;
        f.b.get(inst);
        f.b.call(self.rt.release);
        first
    }
}

/// An argument of a host call: a constant or a local.
enum Arg4 {
    Const(i32),
    Local(u32),
}

fn self_string() -> TyId {
    Types::prim(Prim::String)
}
