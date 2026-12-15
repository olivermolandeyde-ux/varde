// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `varde dap`: a Debug Adapter Protocol server over stdio (V12.9).
//!
//! It drives the same `debug::Session` as `varde debug`, so a client such as
//! VS Code gets the breakpoints, steps, call stack and values of V12.8. The
//! granularity is the same: breakpoints sit on the line where a function is
//! declared, and a step moves from function to function (D176).

use std::io::{Read, Write};

use varde_syntax::Lang;
use varde_wasm::Step;

use crate::debug::{Event, Session};
use crate::json::Json;
use crate::lsp::{read_message, write_message};

/// The thread every program runs on.
const THREAD: i64 = 1;

/// One debug adapter: feed it requests, get responses and events back.
pub struct Adapter {
    lang: Lang,
    seq: i64,
    session: Option<Session>,
    path: String,
    /// The lines the client set breakpoints on, until the program starts.
    pending_lines: Vec<usize>,
    /// Whether `launch` has run and `configurationDone` has not.
    launched: bool,
    pub exit: bool,
}

fn obj(fields: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn text(s: &str) -> Json {
    Json::Str(s.to_string())
}

fn num(n: usize) -> Json {
    Json::Num(n as f64)
}

impl Adapter {
    pub fn new(lang: Lang) -> Adapter {
        Adapter {
            lang,
            seq: 0,
            session: None,
            path: String::new(),
            pending_lines: Vec::new(),
            launched: false,
            exit: false,
        }
    }

    fn next_seq(&mut self) -> Json {
        self.seq += 1;
        Json::Num(self.seq as f64)
    }

    fn event(&mut self, name: &str, body: Json) -> Json {
        obj(vec![
            ("seq", self.next_seq()),
            ("type", text("event")),
            ("event", text(name)),
            ("body", body),
        ])
    }

    fn response(&mut self, request: &Json, body: Result<Json, String>) -> Json {
        let command = request.get("command").and_then(Json::str).unwrap_or("");
        let id = request.get("seq").cloned().unwrap_or(Json::Num(0.0));
        let mut fields = vec![
            ("seq", self.next_seq()),
            ("type", text("response")),
            ("request_seq", id),
            ("success", Json::Bool(body.is_ok())),
            ("command", text(command)),
        ];
        match body {
            Ok(body) => fields.push(("body", body)),
            Err(message) => fields.push(("message", Json::Str(message))),
        }
        obj(fields)
    }

    fn name(&self) -> String {
        std::path::Path::new(&self.path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    /// Handles one message from the client.
    pub fn handle(&mut self, message: &Json) -> Vec<Json> {
        if message.get("type").and_then(Json::str) != Some("request") {
            return Vec::new();
        }
        let command = message.get("command").and_then(Json::str).unwrap_or("");
        let args = message.get("arguments").cloned().unwrap_or(Json::Null);
        let no = self.lang == Lang::Norwegian;
        let mut out = Vec::new();
        let body = match command {
            "initialize" => {
                let reply = obj(vec![
                    ("supportsConfigurationDoneRequest", Json::Bool(true)),
                    ("supportsTerminateRequest", Json::Bool(false)),
                ]);
                let response = self.response(message, Ok(reply));
                out.push(response);
                out.push(self.event("initialized", obj(vec![])));
                return out;
            }
            "launch" => self.launch(&args),
            "setBreakpoints" => self.set_breakpoints(&args),
            "configurationDone" => {
                let ack = self.response(message, Ok(obj(vec![])));
                out.push(ack);
                if let Some(session) = self.session.as_mut() {
                    session.start();
                    let events = self.run(None);
                    out.extend(events);
                }
                return out;
            }
            "threads" => Ok(obj(vec![(
                "threads",
                Json::Arr(vec![obj(vec![
                    ("id", Json::Num(THREAD as f64)),
                    ("name", text("main")),
                ])]),
            )])),
            "stackTrace" => self.stack_trace(),
            "scopes" => {
                let frame = args.get("frameId").and_then(Json::int).unwrap_or(0);
                Ok(obj(vec![(
                    "scopes",
                    Json::Arr(vec![obj(vec![
                        ("name", text(if no { "Lokale" } else { "Locals" })),
                        ("variablesReference", Json::Num((frame + 1) as f64)),
                        ("expensive", Json::Bool(false)),
                    ])]),
                )]))
            }
            "variables" => self.variables(&args),
            "continue" | "next" | "stepIn" | "stepOut" => {
                let step = match command {
                    "continue" => Step::Continue,
                    "next" => Step::Over,
                    "stepIn" => Step::Into,
                    _ => Step::Out,
                };
                let ack = self.response(
                    message,
                    Ok(if command == "continue" {
                        obj(vec![("allThreadsContinued", Json::Bool(true))])
                    } else {
                        obj(vec![])
                    }),
                );
                out.push(ack);
                if self.session.as_ref().is_some_and(|s| !s.is_finished()) {
                    let events = self.run(Some(step));
                    out.extend(events);
                }
                return out;
            }
            "disconnect" => {
                self.exit = true;
                Ok(obj(vec![]))
            }
            other => Err(if no {
                format!("ukjent forespørsel '{other}'")
            } else {
                format!("unsupported request '{other}'")
            }),
        };
        let response = self.response(message, body);
        out.push(response);
        out
    }

    fn launch(&mut self, args: &Json) -> Result<Json, String> {
        let program = args
            .get("program")
            .and_then(Json::str)
            .ok_or("launch needs a 'program'")?;
        let src = std::fs::read_to_string(program).map_err(|e| format!("{program}: {e}"))?;
        let file = std::path::Path::new(program)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let session = Session::new(&src, &file).map_err(|diags| {
            diags
                .iter()
                .map(|d| d.message.clone())
                .collect::<Vec<_>>()
                .join("; ")
        })?;
        self.session = Some(session);
        self.path = program.to_string();
        self.launched = true;
        if !self.pending_lines.is_empty() {
            let lines = self.pending_lines.clone();
            if let Some(session) = self.session.as_mut() {
                session.set_line_breakpoints(&lines);
            }
        }
        Ok(obj(vec![]))
    }

    fn set_breakpoints(&mut self, args: &Json) -> Result<Json, String> {
        let lines: Vec<usize> = args
            .get("breakpoints")
            .and_then(Json::arr)
            .unwrap_or(&[])
            .iter()
            .filter_map(|b| b.get("line").and_then(Json::int))
            .filter(|n| *n > 0)
            .map(|n| n as usize)
            .collect();
        let answers = match self.session.as_mut() {
            Some(session) => session.set_line_breakpoints(&lines),
            None => {
                self.pending_lines = lines.clone();
                vec![None; lines.len()]
            }
        };
        let breakpoints = lines
            .iter()
            .zip(&answers)
            .map(|(line, name)| {
                let mut fields = vec![
                    ("verified", Json::Bool(name.is_some())),
                    ("line", num(*line)),
                ];
                if name.is_none() {
                    fields.push((
                        "message",
                        text(if self.lang == Lang::Norwegian {
                            "ingen funksjon er deklarert på denne linjen"
                        } else {
                            "no function is declared on this line"
                        }),
                    ));
                }
                obj(fields)
            })
            .collect();
        Ok(obj(vec![("breakpoints", Json::Arr(breakpoints))]))
    }

    fn stack_trace(&mut self) -> Result<Json, String> {
        let frames = self.session.as_ref().map(|s| s.stack()).unwrap_or_default();
        let name = self.name();
        let path = self.path.clone();
        let list: Vec<Json> = frames
            .iter()
            .enumerate()
            .map(|(i, (function, line, column))| {
                obj(vec![
                    ("id", num(i)),
                    ("name", Json::Str(function.clone())),
                    (
                        "source",
                        obj(vec![
                            ("name", Json::Str(name.clone())),
                            ("path", Json::Str(path.clone())),
                        ]),
                    ),
                    ("line", num(*line)),
                    ("column", num(*column)),
                ])
            })
            .collect();
        Ok(obj(vec![
            ("totalFrames", num(list.len())),
            ("stackFrames", Json::Arr(list)),
        ]))
    }

    fn variables(&mut self, args: &Json) -> Result<Json, String> {
        let reference = args
            .get("variablesReference")
            .and_then(Json::int)
            .unwrap_or(0);
        let no = self.lang == Lang::Norwegian;
        let values = (reference >= 1)
            .then(|| {
                self.session
                    .as_ref()
                    .and_then(|s| s.variables((reference - 1) as usize, no))
            })
            .flatten()
            .unwrap_or_default();
        let list = values
            .into_iter()
            .map(|(name, value)| {
                obj(vec![
                    ("name", Json::Str(name)),
                    ("value", Json::Str(value)),
                    ("variablesReference", Json::Num(0.0)),
                ])
            })
            .collect();
        Ok(obj(vec![("variables", Json::Arr(list))]))
    }

    /// Runs the program to its next stop and reports what happened as events.
    fn run(&mut self, step: Option<Step>) -> Vec<Json> {
        let Some(session) = self.session.as_mut() else {
            return Vec::new();
        };
        let advance = session.advance(step);
        let mut events = Vec::new();
        for line in advance.output {
            let e = self.event(
                "output",
                obj(vec![
                    ("category", text("stdout")),
                    ("output", Json::Str(format!("{line}\n"))),
                ]),
            );
            events.push(e);
        }
        let stopped = |this: &mut Adapter, reason: &str| {
            this.event(
                "stopped",
                obj(vec![
                    ("reason", text(reason)),
                    ("threadId", Json::Num(THREAD as f64)),
                    ("allThreadsStopped", Json::Bool(true)),
                ]),
            )
        };
        let reason = if matches!(step, None | Some(Step::Continue)) {
            "breakpoint"
        } else {
            "step"
        };
        match advance.event {
            Event::Entered(..) | Event::Returned(..) => {
                let e = stopped(self, reason);
                events.push(e);
            }
            Event::Ended => {
                let e = self.event("terminated", obj(vec![]));
                events.push(e);
            }
            Event::Trapped(trap, _) => {
                let e = self.event(
                    "output",
                    obj(vec![
                        ("category", text("stderr")),
                        ("output", Json::Str(format!("{trap}\n"))),
                    ]),
                );
                events.push(e);
                let e = self.event("terminated", obj(vec![]));
                events.push(e);
            }
        }
        events
    }
}

/// Serves the protocol on `input` and `output` until the client disconnects.
pub fn serve(input: &mut impl Read, output: &mut impl Write, lang: Lang) -> Result<(), String> {
    let mut adapter = Adapter::new(lang);
    while let Some(body) = read_message(input)? {
        let Ok(message) = Json::parse(&body) else {
            continue;
        };
        for reply in adapter.handle(&message) {
            write_message(output, &reply.write())?;
        }
        if adapter.exit {
            break;
        }
    }
    Ok(())
}

/// `varde dap`: the protocol on stdin and stdout.
pub fn serve_stdio(lang: Lang) -> Result<(), String> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    serve(&mut input, &mut output, lang)
}
