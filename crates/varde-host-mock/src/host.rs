// SPDX-License-Identifier: Apache-2.0
//! The mock host of docs/tindr-api.md for apps and services (D33): the UI
//! is a text tree the test reads and presses, handles are numbers checked
//! on every call.

use std::collections::HashMap;
use wasmi::{Caller, Config, Engine, Instance, Linker, Memory, Module, Store};

/// What a handle number stands for in one module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handle {
    Log,
    Ui,
    Clock,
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
        Some(h) if h == want => Ok(()),
        Some(h) => Err(format!("handle {handle} is a {h:?}, not a {want:?}")),
        None => Err(format!("handle {handle} does not exist")),
    }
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
