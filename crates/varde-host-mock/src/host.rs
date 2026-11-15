// SPDX-License-Identifier: Apache-2.0
//! The mock host of docs/tindr-api.md for apps and services (D33): the UI
//! is a text tree the test reads and presses, handles are numbers checked
//! on every call.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use wasmi::{Caller, Config, Engine, Instance, Linker, Memory, Module, Store};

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
    store: Store<State>,
    instance: Instance,
    id: usize,
    world: World,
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
        let _ = std::fs::remove_dir_all(&self.store.data().root);
    }
}

type R<T> = Result<T, String>;

fn memory(caller: &mut Caller<'_, State>) -> R<Memory> {
    caller
        .get_export("memory")
        .and_then(|e| e.into_memory())
        .ok_or_else(|| "the module has no memory".to_string())
}

fn read_text(caller: &mut Caller<'_, State>, ptr: i32, len: i32) -> R<String> {
    let mem = memory(caller)?;
    let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
    let data = mem.data(&*caller);
    let end = ptr
        .checked_add(len)
        .filter(|e| *e <= data.len())
        .ok_or("text is outside memory")?;
    String::from_utf8(data[ptr..end].to_vec()).map_err(|_| "text is not UTF-8".to_string())
}

fn check(caller: &Caller<'_, State>, handle: i32, want: &Handle) -> R<()> {
    match caller.data().handles.get(&handle) {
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
fn get(caller: &Caller<'_, State>, handle: i32, want: &Handle) -> R<Handle> {
    check(caller, handle, want)?;
    Ok(caller.data().handles[&handle].clone())
}

/// A name from the app: relative, no `..`, no NUL.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\0')
        && !name.split('/').any(|p| p == "..")
}

fn write_mem(caller: &mut Caller<'_, State>, ptr: i32, bytes: &[u8]) -> R<()> {
    let mem = memory(caller)?;
    let at = ptr as u32 as usize;
    mem.write(&mut *caller, at, bytes)
        .map_err(|_| "buffer is outside memory".to_string())
}

fn read_bytes(caller: &mut Caller<'_, State>, ptr: i32, len: i32) -> R<Vec<u8>> {
    let mem = memory(caller)?;
    let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
    let data = mem.data(&*caller);
    let end = ptr
        .checked_add(len)
        .filter(|e| *e <= data.len())
        .ok_or("buffer is outside memory")?;
    Ok(data[ptr..end].to_vec())
}

fn trap(message: String) -> wasmi::Error {
    wasmi::Error::new(message)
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
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|e| format!("invalid module: {e}"))?;
        let mut state = State::default();
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        state.root = std::env::temp_dir().join(format!(
            "varde-mock-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&state.root).map_err(|e| e.to_string())?;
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
        let mut store = Store::new(&engine, state);
        store.set_fuel(crate::FUEL).map_err(|e| e.to_string())?;
        let mut linker: Linker<State> = Linker::new(&engine);
        let host = varde_rt::HOST_MODULE;
        fn link(e: impl std::fmt::Display) -> String {
            format!("link error: {e}")
        }

        linker
            .func_wrap(
                host,
                "log_write",
                |mut c: Caller<'_, State>,
                 h: i32,
                 ptr: i32,
                 len: i32|
                 -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Log).map_err(trap)?;
                    let text = read_text(&mut c, ptr, len).map_err(trap)?;
                    let log = &mut c.data_mut().log;
                    log.push_str(&text);
                    log.push('\n');
                    Ok(())
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "ui_begin",
                |mut c: Caller<'_, State>, h: i32| -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Ui).map_err(trap)?;
                    let s = c.data_mut();
                    s.next.clear();
                    s.drawing = true;
                    Ok(())
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "ui_node",
                |mut c: Caller<'_, State>,
                 h: i32,
                 id: i32,
                 parent: i32,
                 kind: i32|
                 -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Ui).map_err(trap)?;
                    let s = c.data_mut();
                    if !s.drawing {
                        return Err(trap("ui_node outside ui_begin".into()));
                    }
                    if !(1..=6).contains(&kind) {
                        return Err(trap(format!("unknown node kind {kind}")));
                    }
                    if s.next.iter().any(|n| n.id == id) {
                        return Err(trap(format!("node id {id} is used twice")));
                    }
                    if parent != 0 && !s.next.iter().any(|n| n.id == parent) {
                        return Err(trap(format!("node {id} has an unknown parent {parent}")));
                    }
                    s.next.push(Node {
                        id,
                        parent,
                        kind,
                        ..Node::default()
                    });
                    Ok(())
                },
            )
            .map_err(link)?;
        for name in ["ui_text", "ui_hint"] {
            linker
                .func_wrap(
                    host,
                    name,
                    move |mut c: Caller<'_, State>,
                          h: i32,
                          id: i32,
                          ptr: i32,
                          len: i32|
                          -> Result<(), wasmi::Error> {
                        check(&c, h, &Handle::Ui).map_err(trap)?;
                        let text = read_text(&mut c, ptr, len).map_err(trap)?;
                        let node = c
                            .data_mut()
                            .next
                            .iter_mut()
                            .find(|n| n.id == id)
                            .ok_or_else(|| trap(format!("{name}: no node {id}")))?;
                        if name == "ui_text" {
                            node.text = text;
                        } else {
                            node.hint = text;
                        }
                        Ok(())
                    },
                )
                .map_err(link)?;
        }
        linker
            .func_wrap(
                host,
                "ui_prop",
                |mut c: Caller<'_, State>,
                 h: i32,
                 id: i32,
                 prop: i32,
                 value: i32|
                 -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Ui).map_err(trap)?;
                    let node = c
                        .data_mut()
                        .next
                        .iter_mut()
                        .find(|n| n.id == id)
                        .ok_or_else(|| trap(format!("ui_prop: no node {id}")))?;
                    node.props.push((prop, value));
                    Ok(())
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "ui_on",
                |mut c: Caller<'_, State>,
                 h: i32,
                 id: i32,
                 event: i32,
                 callback: i32|
                 -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Ui).map_err(trap)?;
                    let node = c
                        .data_mut()
                        .next
                        .iter_mut()
                        .find(|n| n.id == id)
                        .ok_or_else(|| trap(format!("ui_on: no node {id}")))?;
                    node.on.push((event, callback));
                    Ok(())
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "ui_commit",
                |mut c: Caller<'_, State>, h: i32| -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Ui).map_err(trap)?;
                    let s = c.data_mut();
                    s.tree = std::mem::take(&mut s.next);
                    s.drawing = false;
                    Ok(())
                },
            )
            .map_err(link)?;
        for name in ["clock_now", "clock_monotonic"] {
            linker
                .func_wrap(
                    host,
                    name,
                    move |c: Caller<'_, State>, h: i32| -> Result<i64, wasmi::Error> {
                        check(&c, h, &Handle::Clock).map_err(trap)?;
                        let ms = c.data().now;
                        Ok(if name == "clock_now" {
                            ms
                        } else {
                            ms * 1_000_000
                        })
                    },
                )
                .map_err(link)?;
        }
        linker
            .func_wrap(
                host,
                "clock_sleep",
                |mut c: Caller<'_, State>, h: i32, ms: i64| -> Result<i32, wasmi::Error> {
                    check(&c, h, &Handle::Clock).map_err(trap)?;
                    let s = c.data_mut();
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
                    Ok(op)
                },
            )
            .map_err(link)?;
        // A blocking sleep holds the instance while time passes.
        linker
            .func_wrap(
                host,
                "clock_sleep_blocking",
                |mut c: Caller<'_, State>, h: i32, ms: i64| -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Clock).map_err(trap)?;
                    c.data_mut().now += ms.max(0);
                    Ok(())
                },
            )
            .map_err(link)?;
        // ----- files -----
        for name in ["files_dir", "dir_subdir"] {
            linker
                .func_wrap(
                    host,
                    name,
                    move |mut c: Caller<'_, State>,
                          h: i32,
                          ptr: i32,
                          len: i32|
                          -> Result<i32, wasmi::Error> {
                        let base = if name == "files_dir" {
                            get(&c, h, &Handle::Files).map_err(trap)?;
                            c.data().root.clone()
                        } else {
                            match get(&c, h, &Handle::Dir(PathBuf::new())).map_err(trap)? {
                                Handle::Dir(p) => p,
                                _ => unreachable!(),
                            }
                        };
                        let text = read_text(&mut c, ptr, len).map_err(trap)?;
                        // A bad name gives 0, not a trap (the contract's rule).
                        if !safe_name(&text) {
                            return Ok(0);
                        }
                        let path = base.join(&text);
                        if std::fs::create_dir_all(&path).is_err() {
                            return Ok(0);
                        }
                        Ok(c.data_mut().new_handle(Handle::Dir(path)))
                    },
                )
                .map_err(link)?;
        }
        for name in ["dir_close", "file_close", "response_close", "gate_close"] {
            linker
                .func_wrap(
                    host,
                    name,
                    move |mut c: Caller<'_, State>, h: i32| -> Result<(), wasmi::Error> {
                        if c.data_mut().handles.remove(&h).is_none() {
                            return Err(trap(format!("{name}: handle {h} does not exist")));
                        }
                        Ok(())
                    },
                )
                .map_err(link)?;
        }
        for name in ["dir_open", "dir_create", "dir_remove"] {
            linker
                .func_wrap(
                    host,
                    name,
                    move |mut c: Caller<'_, State>,
                          h: i32,
                          ptr: i32,
                          len: i32|
                          -> Result<i32, wasmi::Error> {
                        let dir = match get(&c, h, &Handle::Dir(PathBuf::new())).map_err(trap)? {
                            Handle::Dir(p) => p,
                            _ => unreachable!(),
                        };
                        let text = read_text(&mut c, ptr, len).map_err(trap)?;
                        if !safe_name(&text) {
                            return Ok(c.data_mut().op(3, 0));
                        }
                        let path = dir.join(&text);
                        let (status, value) = match name {
                            "dir_open" if path.is_file() => {
                                (0, i64::from(c.data_mut().new_handle(Handle::File(path))))
                            }
                            "dir_open" => (1, 0),
                            "dir_create" => match std::fs::write(&path, b"") {
                                Ok(()) => {
                                    (0, i64::from(c.data_mut().new_handle(Handle::File(path))))
                                }
                                Err(_) => (4, 0),
                            },
                            _ => match std::fs::remove_file(&path) {
                                Ok(()) => (0, 0),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (1, 0),
                                Err(_) => (4, 0),
                            },
                        };
                        Ok(c.data_mut().op(status, value))
                    },
                )
                .map_err(link)?;
        }
        linker
            .func_wrap(
                host,
                "file_read",
                |mut c: Caller<'_, State>,
                 h: i32,
                 buf: i32,
                 len: i32,
                 offset: i64|
                 -> Result<i32, wasmi::Error> {
                    let Handle::File(path) =
                        get(&c, h, &Handle::File(PathBuf::new())).map_err(trap)?
                    else {
                        unreachable!()
                    };
                    let data = std::fs::read(&path).map_err(|e| trap(e.to_string()))?;
                    let from = (offset.max(0) as usize).min(data.len());
                    let n = (len.max(0) as usize).min(data.len() - from);
                    write_mem(&mut c, buf, &data[from..from + n]).map_err(trap)?;
                    Ok(c.data_mut().op(0, n as i64))
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "file_write",
                |mut c: Caller<'_, State>,
                 h: i32,
                 ptr: i32,
                 len: i32,
                 offset: i64|
                 -> Result<i32, wasmi::Error> {
                    let Handle::File(path) =
                        get(&c, h, &Handle::File(PathBuf::new())).map_err(trap)?
                    else {
                        unreachable!()
                    };
                    let bytes = read_bytes(&mut c, ptr, len).map_err(trap)?;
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
                    Ok(c.data_mut().op(status, value))
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "file_size",
                |mut c: Caller<'_, State>, h: i32| -> Result<i32, wasmi::Error> {
                    let Handle::File(path) =
                        get(&c, h, &Handle::File(PathBuf::new())).map_err(trap)?
                    else {
                        unreachable!()
                    };
                    let (status, value) = match std::fs::metadata(&path) {
                        Ok(m) => (0, m.len() as i64),
                        Err(_) => (1, 0),
                    };
                    Ok(c.data_mut().op(status, value))
                },
            )
            .map_err(link)?;
        // The blocking forms (services only). A negative result is
        // -(status code), the contract's rule for `blocking fn`.
        linker
            .func_wrap(
                host,
                "file_size_now",
                |c: Caller<'_, State>, h: i32| -> Result<i64, wasmi::Error> {
                    let Handle::File(path) =
                        get(&c, h, &Handle::File(PathBuf::new())).map_err(trap)?
                    else {
                        unreachable!()
                    };
                    Ok(match std::fs::metadata(&path) {
                        Ok(m) => m.len() as i64,
                        // Not there: status 1 (`finnesIkke`).
                        Err(_) => -1,
                    })
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "file_read_now",
                |mut c: Caller<'_, State>,
                 h: i32,
                 buf: i32,
                 len: i32,
                 offset: i64|
                 -> Result<i32, wasmi::Error> {
                    let Handle::File(path) =
                        get(&c, h, &Handle::File(PathBuf::new())).map_err(trap)?
                    else {
                        unreachable!()
                    };
                    let Ok(data) = std::fs::read(&path) else {
                        return Ok(-4);
                    };
                    let from = (offset.max(0) as usize).min(data.len());
                    let n = (len.max(0) as usize).min(data.len() - from);
                    write_mem(&mut c, buf, &data[from..from + n]).map_err(trap)?;
                    Ok(n as i32)
                },
            )
            .map_err(link)?;
        // ----- net -----
        linker
            .func_wrap(
                host,
                "net_get",
                |mut c: Caller<'_, State>,
                 h: i32,
                 ptr: i32,
                 len: i32|
                 -> Result<i32, wasmi::Error> {
                    check(&c, h, &Handle::Net).map_err(trap)?;
                    let url = read_text(&mut c, ptr, len).map_err(trap)?;
                    let page = c.data().pages.get(&url).cloned();
                    let (status, value) = match page {
                        Some((code, body)) => (
                            0,
                            i64::from(c.data_mut().new_handle(Handle::Response {
                                status: code,
                                body,
                                pos: 0,
                            })),
                        ),
                        // The fake network knows no such address.
                        None => (4, 0),
                    };
                    Ok(c.data_mut().op(status, value))
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "response_status",
                |c: Caller<'_, State>, h: i32| -> Result<i32, wasmi::Error> {
                    match get(
                        &c,
                        h,
                        &Handle::Response {
                            status: 0,
                            body: vec![],
                            pos: 0,
                        },
                    )
                    .map_err(trap)?
                    {
                        Handle::Response { status, .. } => Ok(status),
                        _ => unreachable!(),
                    }
                },
            )
            .map_err(link)?;
        linker
            .func_wrap(
                host,
                "response_read",
                |mut c: Caller<'_, State>,
                 h: i32,
                 buf: i32,
                 len: i32|
                 -> Result<i32, wasmi::Error> {
                    let Handle::Response { body, pos, .. } = get(
                        &c,
                        h,
                        &Handle::Response {
                            status: 0,
                            body: vec![],
                            pos: 0,
                        },
                    )
                    .map_err(trap)?
                    else {
                        unreachable!()
                    };
                    let n = (len.max(0) as usize).min(body.len() - pos);
                    write_mem(&mut c, buf, &body[pos..pos + n]).map_err(trap)?;
                    if let Some(Handle::Response { pos, .. }) = c.data_mut().handles.get_mut(&h) {
                        *pos += n;
                    }
                    Ok(c.data_mut().op(0, n as i64))
                },
            )
            .map_err(link)?;
        // ----- gates -----
        let w = world.clone();
        linker
            .func_wrap(
                host,
                "gate_call",
                move |mut c: Caller<'_, State>,
                      h: i32,
                      ptr: i32,
                      len: i32,
                      rptr: i32,
                      rcap: i32|
                      -> Result<i32, wasmi::Error> {
                    let Handle::Gate(service) =
                        get(&c, h, &Handle::Gate(String::new())).map_err(trap)?
                    else {
                        unreachable!()
                    };
                    let bytes = read_bytes(&mut c, ptr, len).map_err(trap)?;
                    let op = c.data_mut().gate_op();
                    let request = {
                        let mut sh = w.shared.lock().expect("world");
                        sh.next_request += 1;
                        let request = sh.next_request;
                        sh.calls.insert(
                            request,
                            Call {
                                client: id,
                                op,
                                service: service.clone(),
                                reply_ptr: rptr,
                                reply_cap: rcap,
                            },
                        );
                        request
                    };
                    w.deliver(&service, request, &bytes);
                    Ok(op)
                },
            )
            .map_err(link)?;
        let w = world.clone();
        linker
            .func_wrap(
                host,
                "gate_reply",
                move |mut c: Caller<'_, State>,
                      h: i32,
                      request: i32,
                      status: i32,
                      ptr: i32,
                      len: i32|
                      -> Result<(), wasmi::Error> {
                    check(&c, h, &Handle::Gate(String::new())).map_err(trap)?;
                    let bytes = if len > 0 {
                        read_bytes(&mut c, ptr, len).map_err(trap)?
                    } else {
                        Vec::new()
                    };
                    let mut sh = w.shared.lock().expect("world");
                    let call = sh
                        .calls
                        .remove(&request)
                        .ok_or_else(|| trap(format!("gate_reply: no request {request}")))?;
                    sh.replies.push(Reply {
                        client: call.client,
                        op: call.op,
                        status,
                        bytes,
                        reply_ptr: call.reply_ptr,
                        reply_cap: call.reply_cap,
                    });
                    Ok(())
                },
            )
            .map_err(link)?;
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| format!("instantiation failed: {e}"))?;
        Ok(App {
            store,
            instance,
            id,
            world: world.clone(),
        })
    }

    fn call0(&mut self, name: &str) -> R<()> {
        let f = self
            .instance
            .get_typed_func::<(), ()>(&self.store, name)
            .map_err(|e| format!("no usable '{name}' export: {e}"))?;
        f.call(&mut self.store, ())
            .map_err(|e| format!("trap: {e}"))
    }

    /// Calls `start`: the app draws its first picture.
    pub fn start(&mut self) -> R<()> {
        self.call0("start")
    }

    /// Everything the app logged (with `print` or a `Log` handle).
    pub fn log(&self) -> &str {
        &self.store.data().log
    }

    /// The current UI tree.
    pub fn nodes(&self) -> &[Node] {
        &self.store.data().tree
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
        walk(&self.store.data().tree, 0, 0, &mut out);
        out
    }

    fn fire(&mut self, event: i32, callback: i32, data: Option<&str>) -> R<()> {
        match data {
            None => {
                let f = self
                    .instance
                    .get_typed_func::<(i32, i32, i32), ()>(&self.store, "ui_event")
                    .map_err(|e| format!("no usable 'ui_event' export: {e}"))?;
                let _ = event;
                f.call(&mut self.store, (callback, 0, 0))
                    .map_err(|e| format!("trap: {e}"))
            }
            Some(text) => {
                let alloc = self
                    .instance
                    .get_typed_func::<i32, i32>(&self.store, "alloc")
                    .map_err(|e| format!("no usable 'alloc' export: {e}"))?;
                let ptr = alloc
                    .call(&mut self.store, text.len() as i32)
                    .map_err(|e| format!("trap: {e}"))?;
                let mem = self
                    .instance
                    .get_memory(&self.store, "memory")
                    .ok_or("no memory")?;
                mem.write(&mut self.store, ptr as usize, text.as_bytes())
                    .map_err(|e| e.to_string())?;
                let f = self
                    .instance
                    .get_typed_func::<(i32, i32, i32), ()>(&self.store, "ui_event")
                    .map_err(|e| format!("no usable 'ui_event' export: {e}"))?;
                f.call(&mut self.store, (callback, ptr, text.len() as i32))
                    .map_err(|e| format!("trap: {e}"))
            }
        }
    }

    /// Calls `ui_event` with any numbers at all (for tests that attack the module).
    pub fn event_raw(&mut self, callback: i32, ptr: i32, len: i32) -> R<()> {
        let f = self
            .instance
            .get_typed_func::<(i32, i32, i32), ()>(&self.store, "ui_event")
            .map_err(|e| format!("no usable 'ui_event' export: {e}"))?;
        f.call(&mut self.store, (callback, ptr, len))
            .map_err(|e| format!("trap: {e}"))
    }

    /// The callback a node (found by `find`) registered for `event`.
    fn handler(&self, event: i32, what: &str, find: &dyn Fn(&Node) -> bool) -> R<i32> {
        let node = self
            .nodes()
            .iter()
            .find(|n| find(n))
            .ok_or_else(|| format!("no {what} on screen:\n{}", self.tree()))?;
        node.on
            .iter()
            .find(|(e, _)| *e == event)
            .map(|(_, c)| *c)
            .ok_or_else(|| format!("{what} has no handler for event {event}"))
    }

    /// Presses the button with this title.
    pub fn press(&mut self, title: &str) -> R<()> {
        let cb = self.handler(1, &format!("button {title:?}"), &|n| {
            n.kind == 4 && n.text == title
        })?;
        self.fire(1, cb, None)
    }

    /// Types into the text field with this placeholder (or, without one,
    /// the first field); the app sees the whole new text.
    pub fn type_text(&mut self, hint: &str, text: &str) -> R<()> {
        let cb = self.handler(2, &format!("text field {hint:?}"), &|n| {
            n.kind == 5 && (hint.is_empty() || n.hint == hint)
        })?;
        self.fire(2, cb, Some(text))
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
        self.fire(1, cb, None)
    }

    /// Moves the clock to `ms` milliseconds since 1970 (what `Clock.nå` gives).
    pub fn set_time(&mut self, ms: i64) {
        self.store.data_mut().now = ms;
    }

    /// Moves the clock forward by `ms` and answers every sleep that is due,
    /// earliest first (the app may start new ones, which are answered too
    /// if they are due as well).
    pub fn advance(&mut self, ms: i64) -> R<()> {
        let target = self.store.data().now + ms;
        self.world.clone().advance_services(ms);
        self.settle()?;
        loop {
            let next = {
                let s = self.store.data();
                s.pending
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.due.is_some_and(|d| d <= target))
                    .min_by_key(|(_, p)| (p.due, p.op))
                    .map(|(i, _)| i)
            };
            let Some(i) = next else { break };
            let p = self.store.data_mut().pending.remove(i);
            // Time stands at the moment the sleep was due while it is answered.
            if let Some(d) = p.due {
                let s = self.store.data_mut();
                s.now = s.now.max(d);
            }
            self.answer(p.op, p.status, p.value)?;
        }
        self.store.data_mut().now = target;
        Ok(())
    }

    /// Calls the module's `resume` for an operation.
    /// Answers an operation with anything at all (for tests that attack the module).
    pub fn answer(&mut self, op: i32, status: i32, value: i64) -> R<()> {
        let f = self
            .instance
            .get_typed_func::<(i32, i32, i64), ()>(&self.store, "resume")
            .map_err(|e| format!("no usable 'resume' export: {e}"))?;
        f.call(&mut self.store, (op, status, value))
            .map_err(|e| format!("trap: {e}"))
    }

    /// Answers every operation that is ready (file and network operations
    /// are, and sleeps that are due), in the order they were started,
    /// until nothing more is ready.
    pub fn settle(&mut self) -> R<()> {
        loop {
            // Services may have work of their own, and replies may be waiting.
            let world = self.world.clone();
            world.settle_services();
            let got = self.take_replies()?;
            let next = self
                .store
                .data()
                .pending
                .iter()
                .enumerate()
                .filter(|(_, p)| p.due.is_none() && !p.gate)
                .min_by_key(|(_, p)| p.op)
                .map(|(i, _)| i);
            match next {
                Some(i) => {
                    let p = self.store.data_mut().pending.remove(i);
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
            let mut sh = self.world.shared.lock().expect("world");
            let (mine, rest) = std::mem::take(&mut sh.replies)
                .into_iter()
                .partition(|r| r.client == self.id);
            sh.replies = rest;
            mine
        };
        let any = !mine.is_empty();
        for r in mine {
            self.store.data_mut().pending.retain(|p| p.op != r.op);
            if r.status != 0 {
                self.answer(r.op, r.status, 0)?;
            } else if r.bytes.len() as i64 > i64::from(r.reply_cap) {
                // A reply that does not fit the room the caller made.
                self.answer(r.op, 4, 0)?;
            } else {
                let mem = self
                    .instance
                    .get_memory(&self.store, "memory")
                    .ok_or("no memory")?;
                mem.write(&mut self.store, r.reply_ptr as u32 as usize, &r.bytes)
                    .map_err(|e| e.to_string())?;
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
        self.store
            .set_fuel(crate::SERVICE_FUEL)
            .map_err(|e| e.to_string())?;
        let gate = self
            .store
            .data_mut()
            .new_handle(Handle::Gate(String::new()));
        let alloc = self
            .instance
            .get_typed_func::<i32, i32>(&self.store, "alloc")
            .map_err(|e| format!("no usable 'alloc' export: {e}"))?;
        let ptr = alloc
            .call(&mut self.store, bytes.len() as i32)
            .map_err(|e| format!("trap: {e}"))?;
        let mem = self
            .instance
            .get_memory(&self.store, "memory")
            .ok_or("no memory")?;
        mem.write(&mut self.store, ptr as usize, bytes)
            .map_err(|e| e.to_string())?;
        let f = self
            .instance
            .get_typed_func::<(i32, i32, i32, i32), ()>(&self.store, "gate_message")
            .map_err(|e| format!("no usable 'gate_message' export: {e}"))?;
        f.call(&mut self.store, (gate, request, ptr, bytes.len() as i32))
            .map_err(|e| format!("trap: {e}"))
    }

    /// The app's own storage area on disk (what `Files` is).
    pub fn files_path(&self) -> &std::path::Path {
        &self.store.data().root
    }

    /// Makes `url` known to the fake network.
    pub fn set_page(&mut self, url: &str, status: i32, body: &str) {
        self.store
            .data_mut()
            .pages
            .insert(url.to_string(), (status, body.as_bytes().to_vec()));
    }

    /// How many operations the app is waiting for.
    pub fn pending_ops(&self) -> usize {
        self.store.data().pending.len()
    }

    /// How many heap objects the module still holds (it reports this
    /// itself), for leak tests.
    pub fn live(&mut self) -> Option<i32> {
        let f = self
            .instance
            .get_typed_func::<(), i32>(&self.store, varde_rt::LIVE_EXPORT)
            .ok()?;
        f.call(&mut self.store, ()).ok()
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
            // The service's own clock moves with the world's (without
            // advancing the world twice).
            let world = std::mem::take(&mut app.world);
            let result = app.advance(ms);
            app.world = world;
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
