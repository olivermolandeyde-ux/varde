// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The mock host of docs/tindr-api.md for apps and services (D33): the UI
//! is a text tree the test reads and presses, handles are numbers checked
//! on every call. Apps and services run on `varde-wasm`, Varde's own engine.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use varde_wasm::{Host, Instance, LoadError, Memory, Trap, Value};

/// What a handle number stands for in one module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handle {
    Log,
    Ui,
    Clock,
    Files,
    Dir(PathBuf),
    File(PathBuf),
    Net,
    Response {
        status: i32,
        body: Vec<u8>,
        pos: usize,
    },
    /// A channel to the service of this name (or, inside a service, to
    /// one client).
    Gate(String),
}

impl Handle {
    /// The kind of handle, for the messages and for the check on use.
    fn kind(&self) -> &'static str {
        match self {
            Handle::Log => "Log",
            Handle::Ui => "Ui",
            Handle::Clock => "Clock",
            Handle::Files => "Files",
            Handle::Dir(_) => "Dir",
            Handle::File(_) => "File",
            Handle::Net => "Net",
            Handle::Response { .. } => "Response",
            Handle::Gate(_) => "Gate",
        }
    }
}

/// One node of the UI tree the app described.
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub id: i32,
    pub parent: i32,
    pub kind: i32,
    pub text: String,
    pub hint: String,
    pub props: Vec<(i32, i32)>,
    /// (event, callback)
    pub on: Vec<(i32, i32)>,
    /// The picture this node belongs to (V8.5).
    pub generation: i32,
}

const KINDS: [&str; 7] = [
    "?",
    "Kolonne",
    "Rekke",
    "Tekst",
    "Knapp",
    "Tekstfelt",
    "Avkrysning",
];
const PROPS: [&str; 5] = ["?", "avstand", "stil", "utfylling", "verdi"];
const STEPS: [&str; 6] = ["ingen", "xs", "s", "m", "l", "xl"];
const STYLES: [&str; 3] = ["normal", "dempet", "uthevet"];

#[derive(Default)]
struct State {
    log: String,
    handles: HashMap<i32, Handle>,
    next: Vec<Node>,
    tree: Vec<Node>,
    drawing: bool,
    /// The picture from the latest `ui_begin` (V8.5).
    picture: i32,
    /// Milliseconds the test has moved the clock to.
    now: i64,
    /// Operations the app started and the host has not answered yet.
    pending: Vec<Pending>,
    next_op: i32,
    next_handle: i32,
    /// The app's own storage area (`Files`).
    root: PathBuf,
    /// Pages the fake network knows: url to (status, body).
    pages: HashMap<String, (i32, Vec<u8>)>,
    /// This instance's number in the world, for gate replies.
    id: usize,
    world: World,
}

impl State {
    fn new_handle(&mut self, h: Handle) -> i32 {
        let n = self.next_handle;
        self.next_handle += 1;
        self.handles.insert(n, h);
        n
    }

    /// Starts an operation the host answers when the test settles it.
    fn op(&mut self, status: i32, value: i64) -> i32 {
        self.next_op += 1;
        let op = self.next_op;
        self.pending.push(Pending {
            gate: false,
            op,
            due: None,
            status,
            value,
        });
        op
    }

    /// An operation that a service's reply will complete.
    fn gate_op(&mut self) -> i32 {
        self.next_op += 1;
        let op = self.next_op;
        self.pending.push(Pending {
            gate: true,
            op,
            due: Some(i64::MAX),
            status: 0,
            value: 0,
        });
        op
    }
}

/// An asynchronous host operation that is waiting for its time.
struct Pending {
    /// Answered by a reply from a service, never by time or `settle`.
    gate: bool,
    op: i32,
    /// The time it completes at (for sleeps); `None` waits for the test.
    due: Option<i64>,
    status: i32,
    value: i64,
}

/// A running app (or service) module on the mock host.
pub struct App {
    state: State,
    instance: Instance<'static>,
}

/// What happens to a service that crashes (the `restart` of its source).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    Never,
    /// Start a new instance, up to `max` times in `per_ms` milliseconds.
    Always {
        max: u32,
        per_ms: i64,
    },
    OnFailure,
}

struct Slot {
    wasm: Vec<u8>,
    uses: Vec<Handle>,
    restart: Restart,
    app: Option<App>,
    /// When it crashed, for the `Always` window.
    crashes: Vec<i64>,
    dead: bool,
}

/// A request waiting for its reply.
struct Call {
    client: usize,
    op: i32,
    service: String,
    reply_ptr: i32,
    reply_cap: i32,
}

struct Reply {
    client: usize,
    op: i32,
    status: i32,
    bytes: Vec<u8>,
    reply_ptr: i32,
    reply_cap: i32,
}

#[derive(Default)]
struct Shared {
    services: HashMap<String, Slot>,
    calls: HashMap<i32, Call>,
    replies: Vec<Reply>,
    next_request: i32,
    next_id: usize,
    now: i64,
}

/// Apps and services that can reach each other through gates.
#[derive(Clone, Default)]
pub struct World {
    shared: Arc<Mutex<Shared>>,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.state.root);
    }
}

type R<T> = Result<T, String>;

/// What a host function sees: the app's state and its memory.
struct Ctx<'a> {
    state: &'a mut State,
    mem: &'a mut Memory,
}

fn arg_i32(args: &[Value], i: usize) -> R<i32> {
    args.get(i)
        .and_then(|v| v.as_i32())
        .ok_or_else(|| format!("argument {i} is not an i32"))
}

fn arg_i64(args: &[Value], i: usize) -> R<i64> {
    args.get(i)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| format!("argument {i} is not an i64"))
}

fn read_text(ctx: &mut Ctx, ptr: i32, len: i32) -> R<String> {
    let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
    let bytes = ctx
        .mem
        .read(ptr, len)
        .map_err(|_| "text is outside memory".to_string())?;
    String::from_utf8(bytes.to_vec()).map_err(|_| "text is not UTF-8".to_string())
}

fn read_bytes(ctx: &mut Ctx, ptr: i32, len: i32) -> R<Vec<u8>> {
    let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
    ctx.mem
        .read(ptr, len)
        .map(|b| b.to_vec())
        .map_err(|_| "buffer is outside memory".to_string())
}

fn write_mem(ctx: &mut Ctx, ptr: i32, bytes: &[u8]) -> R<()> {
    ctx.mem
        .write(ptr as u32 as usize, bytes)
        .map_err(|_| "buffer is outside memory".to_string())
}

fn check(state: &State, handle: i32, want: &Handle) -> R<()> {
    match state.handles.get(&handle) {
        Some(h) if h.kind() == want.kind() => Ok(()),
        Some(h) => Err(format!(
            "handle {handle} is a {}, not a {}",
            h.kind(),
            want.kind()
        )),
        None => Err(format!("handle {handle} does not exist")),
    }
}

/// The handle itself (a clone), after checking its kind.
fn get(state: &State, handle: i32, want: &Handle) -> R<Handle> {
    check(state, handle, want)?;
    Ok(state.handles[&handle].clone())
}

/// A name from the app: relative, no `..`, no NUL.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\0')
        && !name.split('/').any(|p| p == "..")
}

impl Host for State {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        if module != varde_rt::HOST_MODULE {
            return Err(Trap::UnsupportedImport);
        }
        let mut ctx = Ctx {
            state: self,
            mem: memory,
        };
        dispatch(&mut ctx, name, args).map_err(Trap::Host)
    }
}

/// Every function of docs/tindr-api.md, by name.
fn none() -> Vec<Value> {
    Vec::new()
}

fn dispatch(ctx: &mut Ctx, name: &str, args: &[Value]) -> R<Vec<Value>> {
    match name {
        // ----- log -----
        "log_write" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Log)?;
            let text = read_text(ctx, arg_i32(args, 1)?, arg_i32(args, 2)?)?;
            let log = &mut ctx.state.log;
            log.push_str(&text);
            log.push('\n');
            Ok(none())
        }
        // ----- UI -----
        "ui_begin" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Ui)?;
            ctx.state.picture = arg_i32(args, 1)?;
            ctx.state.next.clear();
            ctx.state.drawing = true;
            Ok(none())
        }
        "ui_node" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Ui)?;
            let (id, parent, kind) = (arg_i32(args, 1)?, arg_i32(args, 2)?, arg_i32(args, 3)?);
            let s = &mut *ctx.state;
            if !s.drawing {
                return Err("ui_node outside ui_begin".into());
            }
            if !(1..=6).contains(&kind) {
                return Err(format!("unknown node kind {kind}"));
            }
            if s.next.iter().any(|n| n.id == id) {
                return Err(format!("node id {id} is used twice"));
            }
            if parent != 0 && !s.next.iter().any(|n| n.id == parent) {
                return Err(format!("node {id} has an unknown parent {parent}"));
            }
            let picture = s.picture;
            s.next.push(Node {
                id,
                parent,
                kind,
                generation: picture,
                ..Node::default()
            });
            Ok(none())
        }
        "ui_text" | "ui_hint" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Ui)?;
            let id = arg_i32(args, 1)?;
            let text = read_text(ctx, arg_i32(args, 2)?, arg_i32(args, 3)?)?;
            let node = ctx
                .state
                .next
                .iter_mut()
                .find(|n| n.id == id)
                .ok_or_else(|| format!("{name}: no node {id}"))?;
            if name == "ui_text" {
                node.text = text;
            } else {
                node.hint = text;
            }
            Ok(none())
        }
        "ui_prop" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Ui)?;
            let id = arg_i32(args, 1)?;
            let (prop, value) = (arg_i32(args, 2)?, arg_i32(args, 3)?);
            let node = ctx
                .state
                .next
                .iter_mut()
                .find(|n| n.id == id)
                .ok_or_else(|| format!("ui_prop: no node {id}"))?;
            node.props.push((prop, value));
            Ok(none())
        }
        "ui_on" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Ui)?;
            let id = arg_i32(args, 1)?;
            let (event, callback) = (arg_i32(args, 2)?, arg_i32(args, 3)?);
            let node = ctx
                .state
                .next
                .iter_mut()
                .find(|n| n.id == id)
                .ok_or_else(|| format!("ui_on: no node {id}"))?;
            node.on.push((event, callback));
            Ok(none())
        }
        "ui_commit" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Ui)?;
            let s = &mut *ctx.state;
            s.tree = std::mem::take(&mut s.next);
            s.drawing = false;
            Ok(none())
        }
        // ----- clock -----
        "clock_now" | "clock_monotonic" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Clock)?;
            let ms = ctx.state.now;
            let value = if name == "clock_now" {
                ms
            } else {
                ms * 1_000_000
            };
            Ok(vec![Value::i64(value)])
        }
        "clock_sleep" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Clock)?;
            let ms = arg_i64(args, 1)?;
            let s = &mut *ctx.state;
            s.next_op += 1;
            let op = s.next_op;
            let due = s.now + ms.max(0);
            s.pending.push(Pending {
                gate: false,
                op,
                due: Some(due),
                status: 0,
                value: 0,
            });
            Ok(vec![Value::i32(op)])
        }
        // A blocking sleep holds the instance while time passes.
        "clock_sleep_blocking" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Clock)?;
            let ms = arg_i64(args, 1)?;
            ctx.state.now += ms.max(0);
            Ok(none())
        }
        // ----- files -----
        "files_dir" | "dir_subdir" => {
            let h = arg_i32(args, 0)?;
            let base = if name == "files_dir" {
                get(ctx.state, h, &Handle::Files)?;
                ctx.state.root.clone()
            } else {
                match get(ctx.state, h, &Handle::Dir(PathBuf::new()))? {
                    Handle::Dir(p) => p,
                    _ => unreachable!("get checked the kind"),
                }
            };
            let text = read_text(ctx, arg_i32(args, 1)?, arg_i32(args, 2)?)?;
            // A bad name gives 0, not a trap (the contract's rule).
            if !safe_name(&text) {
                return Ok(vec![Value::i32(0)]);
            }
            let path = base.join(&text);
            if std::fs::create_dir_all(&path).is_err() {
                return Ok(vec![Value::i32(0)]);
            }
            Ok(vec![Value::i32(ctx.state.new_handle(Handle::Dir(path)))])
        }
        "dir_close" | "file_close" | "response_close" | "gate_close" => {
            let h = arg_i32(args, 0)?;
            if ctx.state.handles.remove(&h).is_none() {
                return Err(format!("{name}: handle {h} does not exist"));
            }
            Ok(none())
        }
        "dir_open" | "dir_create" | "dir_remove" => {
            let h = arg_i32(args, 0)?;
            let dir = match get(ctx.state, h, &Handle::Dir(PathBuf::new()))? {
                Handle::Dir(p) => p,
                _ => unreachable!("get checked the kind"),
            };
            let text = read_text(ctx, arg_i32(args, 1)?, arg_i32(args, 2)?)?;
            if !safe_name(&text) {
                return Ok(vec![Value::i32(ctx.state.op(3, 0))]);
            }
            let path = dir.join(&text);
            let (status, value) = match name {
                "dir_open" if path.is_file() => {
                    (0, i64::from(ctx.state.new_handle(Handle::File(path))))
                }
                "dir_open" => (1, 0),
                "dir_create" => match std::fs::write(&path, b"") {
                    Ok(()) => (0, i64::from(ctx.state.new_handle(Handle::File(path)))),
                    Err(_) => (4, 0),
                },
                _ => match std::fs::remove_file(&path) {
                    Ok(()) => (0, 0),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (1, 0),
                    Err(_) => (4, 0),
                },
            };
            Ok(vec![Value::i32(ctx.state.op(status, value))])
        }
        "file_read" => {
            let h = arg_i32(args, 0)?;
            let Handle::File(path) = get(ctx.state, h, &Handle::File(PathBuf::new()))? else {
                unreachable!("get checked the kind")
            };
            let data = std::fs::read(&path).map_err(|e| e.to_string())?;
            let from = (arg_i64(args, 3)?.max(0) as usize).min(data.len());
            let n = (arg_i32(args, 2)?.max(0) as usize).min(data.len() - from);
            write_mem(ctx, arg_i32(args, 1)?, &data[from..from + n])?;
            Ok(vec![Value::i32(ctx.state.op(0, n as i64))])
        }
        "file_write" => {
            let h = arg_i32(args, 0)?;
            let Handle::File(path) = get(ctx.state, h, &Handle::File(PathBuf::new()))? else {
                unreachable!("get checked the kind")
            };
            let bytes = read_bytes(ctx, arg_i32(args, 1)?, arg_i32(args, 2)?)?;
            let offset = arg_i64(args, 3)?;
            let mut data = std::fs::read(&path).unwrap_or_default();
            let at = offset.max(0) as usize;
            if data.len() < at + bytes.len() {
                data.resize(at + bytes.len(), 0);
            }
            data[at..at + bytes.len()].copy_from_slice(&bytes);
            let (status, value) = match std::fs::write(&path, &data) {
                Ok(()) => (0, bytes.len() as i64),
                Err(_) => (4, 0),
            };
            Ok(vec![Value::i32(ctx.state.op(status, value))])
        }
        "file_size" => {
            let h = arg_i32(args, 0)?;
            let Handle::File(path) = get(ctx.state, h, &Handle::File(PathBuf::new()))? else {
                unreachable!("get checked the kind")
            };
            let (status, value) = match std::fs::metadata(&path) {
                Ok(m) => (0, m.len() as i64),
                Err(_) => (1, 0),
            };
            Ok(vec![Value::i32(ctx.state.op(status, value))])
        }
        // The blocking forms (services only). A negative result is
        // -(status code), the contract's rule for `blocking fn`.
        "file_size_now" => {
            let h = arg_i32(args, 0)?;
            let Handle::File(path) = get(ctx.state, h, &Handle::File(PathBuf::new()))? else {
                unreachable!("get checked the kind")
            };
            Ok(vec![Value::i64(match std::fs::metadata(&path) {
                Ok(m) => m.len() as i64,
                // Not there: status 1 (`finnesIkke`).
                Err(_) => -1,
            })])
        }
        "file_read_now" => {
            let h = arg_i32(args, 0)?;
            let Handle::File(path) = get(ctx.state, h, &Handle::File(PathBuf::new()))? else {
                unreachable!("get checked the kind")
            };
            let Ok(data) = std::fs::read(&path) else {
                return Ok(vec![Value::i32(-4)]);
            };
            let from = (arg_i64(args, 3)?.max(0) as usize).min(data.len());
            let n = (arg_i32(args, 2)?.max(0) as usize).min(data.len() - from);
            write_mem(ctx, arg_i32(args, 1)?, &data[from..from + n])?;
            Ok(vec![Value::i32(n as i32)])
        }
        // ----- net -----
        "net_get" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Net)?;
            let url = read_text(ctx, arg_i32(args, 1)?, arg_i32(args, 2)?)?;
            let page = ctx.state.pages.get(&url).cloned();
            let (status, value) = match page {
                Some((code, body)) => (
                    0,
                    i64::from(ctx.state.new_handle(Handle::Response {
                        status: code,
                        body,
                        pos: 0,
                    })),
                ),
                // The fake network knows no such address.
                None => (4, 0),
            };
            Ok(vec![Value::i32(ctx.state.op(status, value))])
        }
        "response_status" => {
            let h = arg_i32(args, 0)?;
            match get(
                ctx.state,
                h,
                &Handle::Response {
                    status: 0,
                    body: vec![],
                    pos: 0,
                },
            )? {
                Handle::Response { status, .. } => Ok(vec![Value::i32(status)]),
                _ => unreachable!("get checked the kind"),
            }
        }
        "response_read" => {
            let h = arg_i32(args, 0)?;
            let Handle::Response { body, pos, .. } = get(
                ctx.state,
                h,
                &Handle::Response {
                    status: 0,
                    body: vec![],
                    pos: 0,
                },
            )?
            else {
                unreachable!("get checked the kind")
            };
            let n = (arg_i32(args, 2)?.max(0) as usize).min(body.len() - pos);
            write_mem(ctx, arg_i32(args, 1)?, &body[pos..pos + n])?;
            if let Some(Handle::Response { pos, .. }) = ctx.state.handles.get_mut(&h) {
                *pos += n;
            }
            Ok(vec![Value::i32(ctx.state.op(0, n as i64))])
        }
        // ----- gates -----
        "gate_call" => {
            let h = arg_i32(args, 0)?;
            let Handle::Gate(service) = get(ctx.state, h, &Handle::Gate(String::new()))? else {
                unreachable!("get checked the kind")
            };
            let bytes = read_bytes(ctx, arg_i32(args, 1)?, arg_i32(args, 2)?)?;
            let (rptr, rcap) = (arg_i32(args, 3)?, arg_i32(args, 4)?);
            let op = ctx.state.gate_op();
            let world = ctx.state.world.clone();
            let request = {
                let mut sh = world.shared.lock().expect("world");
                sh.next_request += 1;
                let request = sh.next_request;
                sh.calls.insert(
                    request,
                    Call {
                        client: ctx.state.id,
                        op,
                        service: service.clone(),
                        reply_ptr: rptr,
                        reply_cap: rcap,
                    },
                );
                request
            };
            world.deliver(&service, request, &bytes);
            Ok(vec![Value::i32(op)])
        }
        "gate_reply" => {
            let h = arg_i32(args, 0)?;
            check(ctx.state, h, &Handle::Gate(String::new()))?;
            let request = arg_i32(args, 1)?;
            let status = arg_i32(args, 2)?;
            let len = arg_i32(args, 4)?;
            let bytes = if len > 0 {
                read_bytes(ctx, arg_i32(args, 3)?, len)?
            } else {
                Vec::new()
            };
            let world = ctx.state.world.clone();
            let mut sh = world.shared.lock().expect("world");
            let call = sh
                .calls
                .remove(&request)
                .ok_or_else(|| format!("gate_reply: no request {request}"))?;
            sh.replies.push(Reply {
                client: call.client,
                op: call.op,
                status,
                bytes,
                reply_ptr: call.reply_ptr,
                reply_cap: call.reply_cap,
            });
            Ok(none())
        }
        other => Err(format!("unsupported import {other}")),
    }
}

/// Reads the closure table of a module: one `(layout, code, transient)`
/// entry per function table slot, from the `varde.closures` custom section
/// (V8.2).
fn closure_entries(instance: &Instance<'static>) -> R<Vec<(u64, u64, u64)>> {
    let slots = instance.table_len();
    let Some(bytes) = instance.custom_section(varde_rt::CLOSURE_SECTION) else {
        // A table-less module has nothing to preserve; anything else must
        // carry its metadata.
        if slots == 0 {
            return Ok(Vec::new());
        }
        return Err("the module has no closure table; rebuild it with this compiler".into());
    };
    parse_closure_table(bytes, slots)
}

/// Reads one entry per table slot. Every inconsistency is an error: a
/// malformed table must never make a slot go unchecked (D68).
fn parse_closure_table(bytes: &[u8], slots: usize) -> R<Vec<(u64, u64, u64)>> {
    if bytes.len() < 4 {
        return Err("the closure table is cut short".into());
    }
    let version = u32::from_le_bytes(bytes[0..4].try_into().expect("4 bytes"));
    if version != varde_rt::CLOSURE_TABLE_VERSION {
        return Err(format!(
            "the closure table has version {version}, not {}; rebuild the module",
            varde_rt::CLOSURE_TABLE_VERSION
        ));
    }
    let data = &bytes[4..];
    if !data.len().is_multiple_of(24) {
        return Err("the closure table is cut short".into());
    }
    if data.len() / 24 != slots {
        return Err(format!(
            "the closure table has {} entries for {slots} table slots",
            data.len() / 24
        ));
    }
    let (chunks, _) = data.as_chunks::<24>();
    let mut entries = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let layout = u64::from_le_bytes(chunk[0..8].try_into().expect("8 bytes"));
        let code = u64::from_le_bytes(chunk[8..16].try_into().expect("8 bytes"));
        let transient = u64::from_le_bytes(chunk[16..24].try_into().expect("8 bytes"));
        if transient > 1 {
            return Err(format!(
                "the closure table has an invalid transient flag {transient}"
            ));
        }
        entries.push((layout, code, transient));
    }
    Ok(entries)
}

impl App {
    /// Instantiates a module whose handles are `log`, then `Ui` (for apps)
    /// and the given ones, numbered as docs/tindr-api.md says.
    pub fn load(wasm: &[u8], has_window: bool, uses: &[Handle]) -> R<App> {
        Self::load_in(&World::default(), wasm, has_window, uses)
    }

    /// `load`, in a world where gates lead to services.
    pub fn load_in(world: &World, wasm: &[u8], has_window: bool, uses: &[Handle]) -> R<App> {
        let id = {
            let mut sh = world.shared.lock().expect("world");
            sh.next_id += 1;
            sh.next_id
        };
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "varde-mock-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let mut state = State {
            id,
            world: world.clone(),
            root,
            ..State::default()
        };
        state.handles.insert(1, Handle::Log);
        let mut next = 2;
        if has_window {
            state.handles.insert(next, Handle::Ui);
            next += 1;
        }
        for h in uses {
            state.handles.insert(next, h.clone());
            next += 1;
        }
        state.next_handle = next;
        // The engine borrows the module bytes, so the instance owns a copy.
        let instance = Instance::from_owned(wasm.to_vec(), crate::FUEL).map_err(|e| match e {
            LoadError::Decode(e) => format!("invalid module: {e:?}"),
            LoadError::Invalid(e) => format!("invalid module: {e}"),
            LoadError::Trap(t) => format!("trap: {t}"),
        })?;
        Ok(App { state, instance })
    }

    /// Calls an export with the given arguments.
    fn invoke(&mut self, name: &str, args: &[Value]) -> R<Vec<Value>> {
        self.instance
            .export_func(name)
            .ok_or_else(|| format!("no usable '{name}' export: no such export"))?;
        self.instance
            .invoke(&mut self.state, name, args)
            .map_err(|t| format!("trap: {t}"))
    }

    fn call0(&mut self, name: &str) -> R<()> {
        self.invoke(name, &[]).map(|_| ())
    }

    /// Calls `start`: the app draws its first picture.
    pub fn start(&mut self) -> R<()> {
        self.call0("start")
    }

    /// Replaces the app's code while keeping its state (V8, D64).
    ///
    /// The new module must store the same static data, have the same number
    /// of globals and the same memory size, so that its heap lines up with
    /// the old one byte for byte. Pending host operations block a reload:
    /// their closures belong to the old code.
    pub fn reload(&mut self, wasm: &[u8]) -> R<()> {
        if !self.state.pending.is_empty() {
            return Err("reload while a host operation is pending".into());
        }
        let mut new = Instance::from_owned(wasm.to_vec(), crate::FUEL).map_err(|e| match e {
            LoadError::Decode(e) => format!("invalid module: {e:?}"),
            LoadError::Invalid(e) => format!("invalid module: {e}"),
            LoadError::Trap(t) => format!("trap: {t}"),
        })?;
        if new.export_func(varde_rt::RENDER).is_none() {
            return Err("the new module has no 'render' export; only apps can be reloaded".into());
        }
        if new.globals().len() != self.instance.globals().len() {
            return Err("the new module has a different number of globals; restart the app".into());
        }
        // The values are copied by position, so the types must match too:
        // an i32 callback table index in an i64 slot would not be a value
        // the new code can use (V8.4).
        if new.global_types() != self.instance.global_types() {
            return Err("the new module has different globals; restart the app".into());
        }
        // A preserved closure calls host functions by import index. If the
        // new module binds another host interface, its old calls would
        // reach something else (V8.4).
        if new.import_keys() != self.instance.import_keys() {
            return Err("the new module imports another host interface; restart the app".into());
        }
        if new.memory().len() != self.instance.memory().len() {
            return Err("the new module has a different memory size; restart the app".into());
        }
        // A closure value is a heap block whose header is a table index, so
        // preserved state stays valid only while the index space keeps its
        // shape. `render` rebuilds the event handlers afterwards.
        if new.func_count() != self.instance.func_count()
            || new.table_len() != self.instance.table_len()
        {
            return Err("the new module changes the closure table; restart the app".into());
        }
        // A table slot can keep its position and still hold another
        // function. Compare what the slot holds: the captured layout and a
        // fingerprint of the code. Handlers built in a view are transient
        // (render recreates them), so only state closures are compared.
        let old_closures = closure_entries(&self.instance)?;
        let new_closures = closure_entries(&new)?;
        for (old, new) in old_closures.iter().zip(&new_closures) {
            // Every slot carries a fingerprint after V8.2: a preserved
            // index can live in a closure's `HEADER` or in any block's
            // `DROP`, so dropping the slot checks would be unsound.
            let is_slot = old.0 != 0 || old.1 != 0;
            if is_slot && old.2 == 0 && old != new {
                return Err(
                    "the new module changes a closure the app may hold; restart the app".into(),
                );
            }
        }
        // Checked after the closure table, so a changed function set is
        // reported as such rather than as moved static data.
        if new.data_end() != self.instance.data_end() {
            return Err("the new module stores different static data; restart the app".into());
        }
        let start = self.instance.data_end();
        let len = self.instance.memory().len();
        let heap = self
            .instance
            .memory()
            .read(start, len - start)
            .map_err(|e| format!("{e}"))?
            .to_vec();
        let globals = self.instance.globals().to_vec();
        new.memory_mut()
            .write(start, &heap)
            .map_err(|e| format!("{e}"))?;
        new.set_globals(&globals);
        new.invoke(&mut self.state, varde_rt::RENDER, &[])
            .map_err(|t| format!("trap: {t}"))?;
        self.instance = new;
        Ok(())
    }

    /// Everything the app logged (with `print` or a `Log` handle).
    pub fn log(&self) -> &str {
        &self.state.log
    }

    /// The current UI tree.
    pub fn nodes(&self) -> &[Node] {
        &self.state.tree
    }

    /// The UI tree as text, one node per line, children indented.
    pub fn tree(&self) -> String {
        fn line(n: &Node) -> String {
            let mut s = KINDS[n.kind as usize].to_string();
            match n.kind {
                3 | 4 => s.push_str(&format!(" {:?}", n.text)),
                5 => {
                    s.push_str(&format!(" {:?}", n.text));
                    if !n.hint.is_empty() {
                        s.push_str(&format!(" hint {:?}", n.hint));
                    }
                }
                _ => {}
            }
            let props: Vec<String> = n
                .props
                .iter()
                .map(|(p, v)| {
                    let name = PROPS.get(*p as usize).copied().unwrap_or("?");
                    let value = match p {
                        1 | 3 => STEPS.get(*v as usize).copied().unwrap_or("?").to_string(),
                        2 => STYLES.get(*v as usize).copied().unwrap_or("?").to_string(),
                        4 => (if *v != 0 { "på" } else { "av" }).to_string(),
                        _ => v.to_string(),
                    };
                    format!("{name}: {value}")
                })
                .collect();
            if !props.is_empty() {
                s.push_str(&format!(" ({})", props.join(", ")));
            }
            s
        }
        fn walk(nodes: &[Node], parent: i32, depth: usize, out: &mut String) {
            for n in nodes.iter().filter(|n| n.parent == parent) {
                out.push_str(&"  ".repeat(depth));
                out.push_str(&line(n));
                out.push('\n');
                walk(nodes, n.id, depth + 1, out);
            }
        }
        let mut out = String::new();
        walk(&self.state.tree, 0, 0, &mut out);
        out
    }

    fn fire(&mut self, event: i32, callback: i32, picture: i32, data: Option<&str>) -> R<()> {
        let _ = event;
        match data {
            None => self
                .invoke(
                    "ui_event",
                    &[
                        Value::i32(callback),
                        Value::i32(picture),
                        Value::i32(0),
                        Value::i32(0),
                    ],
                )
                .map(|_| ()),
            Some(text) => {
                let ptr = self
                    .invoke("alloc", &[Value::i32(text.len() as i32)])?
                    .first()
                    .and_then(|v| v.as_i32())
                    .ok_or("alloc returned nothing")?;
                self.instance
                    .memory_mut()
                    .write(ptr as u32 as usize, text.as_bytes())
                    .map_err(|_| "buffer is outside memory".to_string())?;
                self.invoke(
                    "ui_event",
                    &[
                        Value::i32(callback),
                        Value::i32(picture),
                        Value::i32(ptr),
                        Value::i32(text.len() as i32),
                    ],
                )
                .map(|_| ())
            }
        }
    }

    /// Calls `ui_event` with any numbers at all, in the current picture
    /// (for tests that attack the module).
    pub fn event_raw(&mut self, callback: i32, ptr: i32, len: i32) -> R<()> {
        let picture = self.state.picture;
        self.event_raw_in(picture, callback, ptr, len)
    }

    /// Calls `ui_event` with an explicit picture number (V8.5), for a host
    /// that kept an event from an older picture.
    pub fn event_raw_in(&mut self, picture: i32, callback: i32, ptr: i32, len: i32) -> R<()> {
        self.invoke(
            "ui_event",
            &[
                Value::i32(callback),
                Value::i32(picture),
                Value::i32(ptr),
                Value::i32(len),
            ],
        )
        .map(|_| ())
    }

    /// The callback a node (found by `find`) registered for `event`, with
    /// the picture it belongs to.
    fn handler(&self, event: i32, what: &str, find: &dyn Fn(&Node) -> bool) -> R<(i32, i32)> {
        let node = self
            .nodes()
            .iter()
            .find(|n| find(n))
            .ok_or_else(|| format!("no {what} on screen:\n{}", self.tree()))?;
        let callback = node
            .on
            .iter()
            .find(|(e, _)| *e == event)
            .map(|(_, c)| *c)
            .ok_or_else(|| format!("{what} has no handler for event {event}"))?;
        Ok((callback, node.generation))
    }

    /// Presses the button with this title.
    pub fn press(&mut self, title: &str) -> R<()> {
        let (cb, picture) = self.handler(1, &format!("button {title:?}"), &|n| {
            n.kind == 4 && n.text == title
        })?;
        self.fire(1, cb, picture, None)
    }

    /// Types into the text field with this placeholder (or, without one,
    /// the first field); the app sees the whole new text.
    pub fn type_text(&mut self, hint: &str, text: &str) -> R<()> {
        let (cb, picture) = self.handler(2, &format!("text field {hint:?}"), &|n| {
            n.kind == 5 && (hint.is_empty() || n.hint == hint)
        })?;
        self.fire(2, cb, picture, Some(text))
    }

    /// Toggles the checkbox that is the `index`-th one on screen.
    pub fn toggle(&mut self, index: usize) -> R<()> {
        let boxes: Vec<&Node> = self.nodes().iter().filter(|n| n.kind == 6).collect();
        let node = boxes
            .get(index)
            .ok_or_else(|| format!("no checkbox {index} on screen"))?;
        let cb = node
            .on
            .iter()
            .find(|(e, _)| *e == 1)
            .map(|(_, c)| *c)
            .ok_or("checkbox has no handler")?;
        self.fire(1, cb, node.generation, None)
    }

    /// Moves the clock to `ms` milliseconds since 1970 (what `Clock.nå` gives).
    pub fn set_time(&mut self, ms: i64) {
        self.state.now = ms;
    }

    /// Moves the clock forward by `ms` and answers every sleep that is due,
    /// earliest first (the app may start new ones, which are answered too
    /// if they are due as well).
    pub fn advance(&mut self, ms: i64) -> R<()> {
        self.state.world.clone().advance_services(ms);
        self.advance_own(ms)
    }

    /// Moves this instance's clock and answers its own sleeps, without
    /// moving the world (the services' own clocks are moved this way).
    fn advance_own(&mut self, ms: i64) -> R<()> {
        let target = self.state.now + ms;
        self.settle()?;
        loop {
            let next = self
                .state
                .pending
                .iter()
                .enumerate()
                .filter(|(_, p)| p.due.is_some_and(|d| d <= target))
                .min_by_key(|(_, p)| (p.due, p.op))
                .map(|(i, _)| i);
            let Some(i) = next else { break };
            let p = self.state.pending.remove(i);
            // Time stands at the moment the sleep was due while it is answered.
            if let Some(d) = p.due {
                self.state.now = self.state.now.max(d);
            }
            self.answer(p.op, p.status, p.value)?;
        }
        self.state.now = target;
        Ok(())
    }

    /// Answers an operation with anything at all (for tests that attack the module).
    pub fn answer(&mut self, op: i32, status: i32, value: i64) -> R<()> {
        self.invoke(
            "resume",
            &[Value::i32(op), Value::i32(status), Value::i64(value)],
        )
        .map(|_| ())
    }

    /// Answers every operation that is ready (file and network operations
    /// are, and sleeps that are due), in the order they were started,
    /// until nothing more is ready.
    pub fn settle(&mut self) -> R<()> {
        loop {
            // Services may have work of their own, and replies may be waiting.
            self.state.world.clone().settle_services();
            let got = self.take_replies()?;
            let next = self
                .state
                .pending
                .iter()
                .enumerate()
                .filter(|(_, p)| p.due.is_none() && !p.gate)
                .min_by_key(|(_, p)| p.op)
                .map(|(i, _)| i);
            match next {
                Some(i) => {
                    let p = self.state.pending.remove(i);
                    self.answer(p.op, p.status, p.value)?;
                }
                None if got => {}
                None => return Ok(()),
            }
        }
    }

    /// Hands the replies the services have sent to the calls of this app.
    fn take_replies(&mut self) -> R<bool> {
        let mine: Vec<Reply> = {
            let mut sh = self.state.world.shared.lock().expect("world");
            let (mine, rest) = std::mem::take(&mut sh.replies)
                .into_iter()
                .partition(|r| r.client == self.state.id);
            sh.replies = rest;
            mine
        };
        let any = !mine.is_empty();
        for r in mine {
            self.state.pending.retain(|p| p.op != r.op);
            if r.status != 0 {
                self.answer(r.op, r.status, 0)?;
            } else if r.bytes.len() as i64 > i64::from(r.reply_cap) {
                // A reply that does not fit the room the caller made.
                self.answer(r.op, 4, 0)?;
            } else {
                self.instance
                    .memory_mut()
                    .write(r.reply_ptr as u32 as usize, &r.bytes)
                    .map_err(|_| "buffer is outside memory".to_string())?;
                self.answer(r.op, 0, r.bytes.len() as i64)?;
            }
        }
        Ok(any)
    }

    /// A request for a service arrives: it gets room through `alloc`, the
    /// bytes, and a call of `gate_message`.
    /// Delivers a request with these exact bytes (for tests that attack the module).
    pub fn deliver_request(&mut self, request: i32, bytes: &[u8]) -> R<()> {
        // A service may block: every message gets a big budget of its own.
        self.instance.set_fuel(crate::SERVICE_FUEL);
        let gate = self.state.new_handle(Handle::Gate(String::new()));
        let ptr = self
            .invoke("alloc", &[Value::i32(bytes.len() as i32)])?
            .first()
            .and_then(|v| v.as_i32())
            .ok_or("alloc returned nothing")?;
        self.instance
            .memory_mut()
            .write(ptr as u32 as usize, bytes)
            .map_err(|_| "buffer is outside memory".to_string())?;
        self.invoke(
            "gate_message",
            &[
                Value::i32(gate),
                Value::i32(request),
                Value::i32(ptr),
                Value::i32(bytes.len() as i32),
            ],
        )
        .map(|_| ())
    }

    /// The app's own storage area on disk (what `Files` is).
    pub fn files_path(&self) -> &std::path::Path {
        &self.state.root
    }

    /// Makes `url` known to the fake network.
    pub fn set_page(&mut self, url: &str, status: i32, body: &str) {
        self.state
            .pages
            .insert(url.to_string(), (status, body.as_bytes().to_vec()));
    }

    /// How many operations the app is waiting for.
    pub fn pending_ops(&self) -> usize {
        self.state.pending.len()
    }

    /// How many heap objects the module still holds (it reports this
    /// itself), for leak tests.
    pub fn live(&mut self) -> Option<i32> {
        self.instance.export_func(varde_rt::LIVE_EXPORT)?;
        self.invoke(varde_rt::LIVE_EXPORT, &[])
            .ok()
            .and_then(|v| v.first().and_then(|v| v.as_i32()))
    }
}

// ----- the world: services, gates, crashes -----

impl World {
    pub fn new() -> World {
        World::default()
    }

    /// Starts a service module. `uses` are its handles (numbered from 2).
    pub fn add_service(&self, name: &str, wasm: &[u8], uses: &[Handle], restart: Restart) -> R<()> {
        let mut app = App::load_in(self, wasm, false, uses)?;
        app.start()?;
        self.shared.lock().expect("world").services.insert(
            name.to_string(),
            Slot {
                wasm: wasm.to_vec(),
                uses: uses.to_vec(),
                restart,
                app: Some(app),
                crashes: Vec::new(),
                dead: false,
            },
        );
        Ok(())
    }

    /// How often a service has crashed.
    pub fn crashes(&self, name: &str) -> usize {
        let sh = self.shared.lock().expect("world");
        sh.services.get(name).map_or(0, |s| s.crashes.len())
    }

    /// Whether the service gave up after too many crashes.
    pub fn is_dead(&self, name: &str) -> bool {
        let sh = self.shared.lock().expect("world");
        sh.services.get(name).is_some_and(|s| s.dead)
    }

    /// What the service logged (since it last started).
    pub fn service_log(&self, name: &str) -> String {
        let sh = self.shared.lock().expect("world");
        sh.services
            .get(name)
            .and_then(|s| s.app.as_ref())
            .map(|a| a.log().to_string())
            .unwrap_or_default()
    }

    /// A request for `service` is delivered; a crash of the service while
    /// it handles it answers every call waiting for it with status 7.
    fn deliver(&self, service: &str, request: i32, bytes: &[u8]) {
        let taken = {
            let mut sh = self.shared.lock().expect("world");
            sh.services
                .get_mut(service)
                .filter(|s| !s.dead)
                .and_then(|s| s.app.take())
        };
        let Some(mut app) = taken else {
            return self.fail(request, 7);
        };
        let result = app.deliver_request(request, bytes);
        match result {
            Ok(()) => {
                if let Some(slot) = self.shared.lock().expect("world").services.get_mut(service) {
                    slot.app = Some(app);
                }
            }
            Err(_) => {
                drop(app);
                self.crash(service);
            }
        }
    }

    /// Answers one call with a status and nothing else.
    fn fail(&self, request: i32, status: i32) {
        let mut sh = self.shared.lock().expect("world");
        if let Some(call) = sh.calls.remove(&request) {
            sh.replies.push(Reply {
                client: call.client,
                op: call.op,
                status,
                bytes: Vec::new(),
                reply_ptr: call.reply_ptr,
                reply_cap: call.reply_cap,
            });
        }
    }

    /// The service crashed: the calls waiting for it fail, and it starts
    /// again if its `restart` allows.
    fn crash(&self, service: &str) {
        let (wasm, uses, restart_ok) = {
            let mut sh = self.shared.lock().expect("world");
            let waiting: Vec<i32> = sh
                .calls
                .iter()
                .filter(|(_, c)| c.service == service)
                .map(|(r, _)| *r)
                .collect();
            for request in waiting {
                if let Some(call) = sh.calls.remove(&request) {
                    sh.replies.push(Reply {
                        client: call.client,
                        op: call.op,
                        status: 7,
                        bytes: Vec::new(),
                        reply_ptr: call.reply_ptr,
                        reply_cap: call.reply_cap,
                    });
                }
            }
            let now = sh.now;
            let Some(slot) = sh.services.get_mut(service) else {
                return;
            };
            slot.crashes.push(now);
            let ok = match slot.restart {
                Restart::Never => false,
                Restart::OnFailure => true,
                Restart::Always { max, per_ms } => {
                    let recent = slot.crashes.iter().filter(|t| now - **t <= per_ms).count();
                    recent as u32 <= max
                }
            };
            if !ok {
                slot.dead = true;
            }
            (slot.wasm.clone(), slot.uses.clone(), ok)
        };
        if !restart_ok {
            return;
        }
        // A fresh instance: its state starts from the beginning.
        match App::load_in(self, &wasm, false, &uses).and_then(|mut a| a.start().map(|()| a)) {
            Ok(app) => {
                if let Some(slot) = self.shared.lock().expect("world").services.get_mut(service) {
                    slot.app = Some(app);
                }
            }
            Err(_) => {
                if let Some(slot) = self.shared.lock().expect("world").services.get_mut(service) {
                    slot.dead = true;
                }
            }
        }
    }

    /// Runs the services' own pending work (answers to their file and
    /// network operations).
    fn settle_services(&self) {
        let names: Vec<String> = self
            .shared
            .lock()
            .expect("world")
            .services
            .keys()
            .cloned()
            .collect();
        for name in names {
            let taken = {
                let mut sh = self.shared.lock().expect("world");
                sh.services.get_mut(&name).and_then(|s| s.app.take())
            };
            let Some(mut app) = taken else { continue };
            match app.settle() {
                Ok(()) => {
                    if let Some(slot) = self.shared.lock().expect("world").services.get_mut(&name) {
                        slot.app = Some(app);
                    }
                }
                Err(_) => {
                    drop(app);
                    self.crash(&name);
                }
            }
        }
    }

    fn advance_services(&self, ms: i64) {
        self.shared.lock().expect("world").now += ms;
        let names: Vec<String> = self
            .shared
            .lock()
            .expect("world")
            .services
            .keys()
            .cloned()
            .collect();
        for name in names {
            let taken = {
                let mut sh = self.shared.lock().expect("world");
                sh.services.get_mut(&name).and_then(|s| s.app.take())
            };
            let Some(mut app) = taken else { continue };
            // The service's own clock moves with the world's, but the world
            // itself is not moved again (and stays reachable in `state`).
            let result = app.advance_own(ms);
            match result {
                Ok(()) => {
                    if let Some(slot) = self.shared.lock().expect("world").services.get_mut(&name) {
                        slot.app = Some(app);
                    }
                }
                Err(_) => {
                    drop(app);
                    self.crash(&name);
                }
            }
        }
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::parse_closure_table;

    fn table(version: u32, entries: &[(u64, u64, u64)]) -> Vec<u8> {
        let mut bytes = version.to_le_bytes().to_vec();
        for (layout, code, transient) in entries {
            bytes.extend_from_slice(&layout.to_le_bytes());
            bytes.extend_from_slice(&code.to_le_bytes());
            bytes.extend_from_slice(&transient.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn accepts_a_complete_table() {
        let bytes = table(varde_rt::CLOSURE_TABLE_VERSION, &[(1, 2, 0), (3, 4, 1)]);
        assert_eq!(
            parse_closure_table(&bytes, 2).expect("parses"),
            vec![(1, 2, 0), (3, 4, 1)]
        );
    }

    #[test]
    fn refuses_another_version() {
        let bytes = table(99, &[(1, 2, 0)]);
        let error = parse_closure_table(&bytes, 1).expect_err("refuses");
        assert!(error.contains("version"), "{error}");
    }

    #[test]
    fn refuses_a_cut_table() {
        let mut bytes = table(varde_rt::CLOSURE_TABLE_VERSION, &[(1, 2, 0)]);
        bytes.pop();
        assert!(parse_closure_table(&bytes, 1).is_err());
        assert!(parse_closure_table(&bytes[..3], 1).is_err());
    }

    #[test]
    fn refuses_a_table_with_fewer_entries_than_slots() {
        let bytes = table(varde_rt::CLOSURE_TABLE_VERSION, &[(1, 2, 0)]);
        let error = parse_closure_table(&bytes, 2).expect_err("refuses");
        assert!(error.contains("entries"), "{error}");
    }

    #[test]
    fn refuses_an_invalid_transient_flag() {
        let bytes = table(varde_rt::CLOSURE_TABLE_VERSION, &[(1, 2, 7)]);
        let error = parse_closure_table(&bytes, 1).expect_err("refuses");
        assert!(error.contains("transient"), "{error}");
    }

    #[test]
    fn accepts_no_slots_and_no_entries() {
        let bytes = table(varde_rt::CLOSURE_TABLE_VERSION, &[]);
        assert!(parse_closure_table(&bytes, 0).expect("parses").is_empty());
    }
}
