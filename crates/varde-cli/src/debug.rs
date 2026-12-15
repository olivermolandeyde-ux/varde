// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `varde debug`: a command-line debugger for a program on Varde's own
//! engine (V12.8).
//!
//! It stops at the entry of functions and steps from function to function
//! (the debug information has no line table, D174). It shows the call stack
//! and the values of the parameters and locals of a frame.

use varde_syntax::Lang;
use varde_wasm::{Instance, Step, Stop, Trap, Value};

use crate::debuginfo::{self, DebugEntry};

/// Where a run stopped.
pub enum Event {
    /// Entered a function: name and place.
    Entered(String, String),
    /// Back in a function: name and place.
    Returned(String, String),
    Ended,
    /// A trap: its text, and whether it came from the host.
    Trapped(String, bool),
}

/// What a run printed and how it stopped.
pub struct Advance {
    pub output: Vec<String>,
    pub event: Event,
}

/// A program stopped, or about to run, under the debugger.
pub struct Session {
    instance: Instance<'static>,
    host: varde_host_mock::MainHost,
    entries: Vec<DebugEntry>,
    file: String,
    breakpoints: Vec<u32>,
    started: bool,
    finished: bool,
    /// How much of the program's output has been shown.
    shown: usize,
}

impl Session {
    /// Compiles `src` as `varde build --debug` does and loads it.
    pub fn new(src: &str, file: &str) -> Result<Session, Vec<varde_syntax::Diagnostic>> {
        let wasm = crate::compile_debug(src, None)?;
        let entries = debuginfo::read(&wasm).unwrap_or_default();
        let mut instance = Instance::from_owned(wasm, varde_host_mock::FUEL).map_err(|e| {
            vec![varde_syntax::Diagnostic::new(
                varde_syntax::Span { start: 0, end: 0 },
                format!("{e:?}"),
            )]
        })?;
        let functions = instance.func_count();
        let mut user = vec![false; functions];
        for e in &entries {
            if let Some(slot) = user.get_mut(e.index as usize) {
                *slot = true;
            }
        }
        instance.enable_debugger(user);
        Ok(Session {
            instance,
            host: varde_host_mock::MainHost::default(),
            entries,
            file: file.to_string(),
            breakpoints: Vec::new(),
            started: false,
            finished: false,
            shown: 0,
        })
    }

    fn entry(&self, func: u32) -> Option<&DebugEntry> {
        self.entries.iter().find(|e| e.index == func)
    }

    fn place(&self, e: &DebugEntry) -> String {
        format!("{}:{}:{}", self.file, e.line, e.column)
    }

    /// The frames of the program, innermost first: (frame index, entry).
    fn frames(&self) -> Vec<(usize, &DebugEntry)> {
        let mut out: Vec<(usize, &DebugEntry)> = self
            .instance
            .call_stack()
            .iter()
            .enumerate()
            .filter_map(|(i, (func, _))| self.entry(*func).map(|e| (i, e)))
            .collect();
        out.reverse();
        out
    }

    /// Runs one command line; the text to show, and whether to end.
    pub fn command(&mut self, line: &str, lang: Lang) -> (String, bool) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(&name) = words.first() else {
            return (String::new(), false);
        };
        let arg = words.get(1).copied();
        let no = lang == Lang::Norwegian;
        let text = match name {
            "quit" | "q" | "avslutt" => return (String::new(), true),
            "break" | "b" | "bryt" => self.set_breakpoint(arg, no),
            "run" | "r" | "kjør" => {
                if self.started {
                    if no {
                        "programmet er allerede startet\n"
                    } else {
                        "the program has already started\n"
                    }
                    .to_string()
                } else {
                    self.start();
                    self.go(None, no)
                }
            }
            "continue" | "c" | "fortsett" => self.go(Some(Step::Continue), no),
            "step" | "s" | "steg" => self.go(Some(Step::Into), no),
            "next" | "n" | "neste" => self.go(Some(Step::Over), no),
            "finish" | "f" | "ut" => self.go(Some(Step::Out), no),
            "bt" | "backtrace" | "spor" => self.backtrace(no),
            "locals" | "lokale" => self.locals(arg, no),
            other => {
                if no {
                    format!(
                        "ukjent kommando '{other}' (break, run, continue, step, next, finish, bt, locals, quit)\n"
                    )
                } else {
                    format!(
                        "unknown command '{other}' (break, run, continue, step, next, finish, bt, locals, quit)\n"
                    )
                }
            }
        };
        (text, false)
    }

    fn set_breakpoint(&mut self, arg: Option<&str>, no: bool) -> String {
        let Some(arg) = arg else {
            return if no {
                "bryt trenger et funksjonsnavn eller en linje\n"
            } else {
                "break needs a function name or a line\n"
            }
            .to_string();
        };
        let found = match arg.parse::<usize>() {
            Ok(line) => self.entries.iter().find(|e| e.line == line),
            Err(_) => self.entries.iter().find(|e| e.name == arg),
        };
        let Some(e) = found else {
            let names: Vec<&str> = self.entries.iter().map(|e| e.name.as_str()).collect();
            return if no {
                format!(
                    "ingen funksjon '{arg}' (programmets funksjoner: {})\n",
                    names.join(", ")
                )
            } else {
                format!(
                    "no function '{arg}' (the program's functions: {})\n",
                    names.join(", ")
                )
            };
        };
        let (index, name, line) = (e.index, e.name.clone(), e.line);
        if !self.breakpoints.contains(&index) {
            self.breakpoints.push(index);
        }
        self.instance.set_breakpoints(&self.breakpoints);
        let n = self.breakpoints.len();
        if no {
            format!("stoppunkt {n} ved {name} (linje {line})\n")
        } else {
            format!("breakpoint {n} at {name} (line {line})\n")
        }
    }

    /// Starts (`step` is `None`) or resumes the run.
    pub fn advance(&mut self, step: Option<Step>) -> Advance {
        let result = match step {
            None => self
                .instance
                .debug_start(&mut self.host, varde_rt::ENTRY, &[]),
            Some(step) => self.instance.debug_resume(&mut self.host, step),
        };
        let log = self.host.log.clone();
        let output = log[self.shown..].lines().map(str::to_string).collect();
        self.shown = log.len();
        let name = |s: &Session, f: u32| match s.entry(f) {
            Some(e) => (e.name.clone(), s.place(e)),
            None => (format!("#{f}"), String::new()),
        };
        let event = match result {
            Ok(Stop::Entered(f)) => Event::Entered(name(self, f).0, name(self, f).1),
            Ok(Stop::Returned(f)) => Event::Returned(name(self, f).0, name(self, f).1),
            Ok(Stop::Finished(_)) => {
                self.finished = true;
                Event::Ended
            }
            Err(trap) => {
                self.finished = true;
                Event::Trapped(trap.to_string(), matches!(trap, Trap::Host(_)))
            }
        };
        Advance { output, event }
    }

    /// Starts or resumes the run and describes where it stopped.
    fn go(&mut self, step: Option<Step>, no: bool) -> String {
        if self.finished {
            return if no {
                "programmet er ferdig\n"
            } else {
                "the program has ended\n"
            }
            .to_string();
        }
        if !self.started {
            return if no {
                "bruk 'run' først\n"
            } else {
                "use 'run' first\n"
            }
            .to_string();
        }
        let advance = self.advance(step);
        let mut out = String::new();
        for line in &advance.output {
            out.push_str(&format!("out: {line}\n"));
        }
        match (advance.event, no) {
            (Event::Entered(n, at), false) => {
                out.push_str(&format!("stopped: entered {n} ({at})\n"))
            }
            (Event::Entered(n, at), true) => out.push_str(&format!("stoppet: inne i {n} ({at})\n")),
            (Event::Returned(n, at), false) => {
                out.push_str(&format!("stopped: back in {n} ({at})\n"))
            }
            (Event::Returned(n, at), true) => {
                out.push_str(&format!("stoppet: tilbake i {n} ({at})\n"))
            }
            (Event::Ended, false) => out.push_str("the program has ended\n"),
            (Event::Ended, true) => out.push_str("programmet er ferdig\n"),
            (Event::Trapped(t, true), _) => out.push_str(&format!("{t}\n")),
            (Event::Trapped(t, false), false) => {
                out.push_str(&format!("the program stopped with: {t}\n"))
            }
            (Event::Trapped(t, false), true) => {
                out.push_str(&format!("programmet stoppet med: {t}\n"))
            }
        }
        out
    }

    /// Marks the program as started; `advance(None)` then runs it.
    pub fn start(&mut self) {
        self.started = true;
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Replaces the breakpoints by the functions declared on `lines`; one
    /// answer per line: the function's name, or `None` when no function
    /// is declared there.
    pub fn set_line_breakpoints(&mut self, lines: &[usize]) -> Vec<Option<String>> {
        self.breakpoints.clear();
        let mut answers = Vec::new();
        for line in lines {
            match self.entries.iter().find(|e| e.line == *line) {
                Some(e) => {
                    let (index, name) = (e.index, e.name.clone());
                    if !self.breakpoints.contains(&index) {
                        self.breakpoints.push(index);
                    }
                    answers.push(Some(name));
                }
                None => answers.push(None),
            }
        }
        self.instance.set_breakpoints(&self.breakpoints);
        answers
    }

    /// The call stack, innermost first: name, line, column.
    pub fn stack(&self) -> Vec<(String, usize, usize)> {
        self.frames()
            .iter()
            .map(|(_, e)| (e.name.clone(), e.line, e.column))
            .collect()
    }

    /// The names and shown values of frame `n` (0 is the innermost).
    pub fn variables(&self, n: usize, no: bool) -> Option<Vec<(String, String)>> {
        let frames = self.frames();
        let (frame, e) = frames.get(n)?;
        let values = self.instance.frame_locals(*frame);
        let extra = values.len().min(e.params.len());
        // A method has `self` before its named parameters.
        let leading = (values.len().min(self.param_count(e.index))).saturating_sub(e.params.len());
        let mut out = Vec::new();
        for (i, v) in values.iter().enumerate() {
            let name = if i < leading {
                "self".to_string()
            } else if i - leading < extra {
                e.params[i - leading].clone()
            } else if no {
                format!("lokal {i}")
            } else {
                format!("local {i}")
            };
            out.push((name, show(*v)));
        }
        Some(out)
    }

    fn backtrace(&self, no: bool) -> String {
        let frames = self.frames();
        if frames.is_empty() {
            return if no {
                "ingen kallstakk\n"
            } else {
                "no call stack\n"
            }
            .to_string();
        }
        let mut out = String::new();
        for (n, (_, e)) in frames.iter().enumerate() {
            out.push_str(&format!("#{n} {} ({})\n", e.name, self.place(e)));
        }
        out
    }

    fn locals(&self, arg: Option<&str>, no: bool) -> String {
        let n = arg.and_then(|a| a.parse::<usize>().ok()).unwrap_or(0);
        let Some(values) = self.variables(n, no) else {
            return if no {
                "ingen slik ramme\n"
            } else {
                "no such frame\n"
            }
            .to_string();
        };
        let mut out = String::new();
        for (name, value) in values {
            out.push_str(&format!("{name} = {value}\n"));
        }
        if out.is_empty() {
            out.push_str(if no {
                "ingen parametre eller lokale verdier\n"
            } else {
                "no parameters or locals\n"
            });
        }
        out
    }

    fn param_count(&self, func: u32) -> usize {
        self.instance.param_count(func).unwrap_or(0)
    }
}

fn show(v: Value) -> String {
    match v {
        Value::I32(n) => format!("{n} (i32)"),
        Value::I64(n) => n.to_string(),
        Value::F32(bits) => f32::from_bits(bits).to_string(),
        Value::F64(bits) => f64::from_bits(bits).to_string(),
    }
}

/// Runs a script of commands (one per line) and returns everything shown,
/// each command echoed after `> `.
pub fn script(
    src: &str,
    file: &str,
    commands: &str,
    lang: Lang,
) -> Result<String, Vec<varde_syntax::Diagnostic>> {
    let mut session = Session::new(src, file)?;
    let mut out = String::new();
    for line in commands.lines() {
        if line.trim().is_empty() {
            continue;
        }
        out.push_str(&format!("> {}\n", line.trim()));
        let (text, quit) = session.command(line, lang);
        out.push_str(&text);
        if quit {
            break;
        }
    }
    Ok(out)
}
