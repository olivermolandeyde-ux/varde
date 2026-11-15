// SPDX-License-Identifier: Apache-2.0
//! The mock host of docs/tindr-api.md for apps and services (D33): the UI
//! is a text tree the test reads and presses, handles are numbers checked
//! on every call.

use std::collections::HashMap;
use std::path::PathBuf;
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
            op,
            due: None,
            status,
            value,
        });
        op
    }
}

/// An asynchronous host operation that is waiting for its time.
struct Pending {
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
                        op,
                        due: Some(due),
                        status: 0,
                        value: 0,
                    });
                    Ok(op)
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
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| format!("instantiation failed: {e}"))?;
        Ok(App { store, instance })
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
    fn answer(&mut self, op: i32, status: i32, value: i64) -> R<()> {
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
            let next = self
                .store
                .data()
                .pending
                .iter()
                .enumerate()
                .filter(|(_, p)| p.due.is_none())
                .min_by_key(|(_, p)| p.op)
                .map(|(i, _)| i);
            let Some(i) = next else { return Ok(()) };
            let p = self.store.data_mut().pending.remove(i);
            self.answer(p.op, p.status, p.value)?;
        }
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
