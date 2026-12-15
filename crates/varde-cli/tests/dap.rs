// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V12.9: `varde dap`, the Debug Adapter Protocol over stdio.

use std::io::{Read, Write};
use std::process::{Command, Stdio};

use varde_cli::dap::Adapter;
use varde_cli::json::Json;
use varde_syntax::Lang;

const SRC: &str = "struct Punkt {\n    var x: Int\n    fn lengde() -> Int { x * 2 }\n}\n\nfn hils(navn: String, alder: Int) -> String {\n    \"Hei \\(navn) \\(alder)\"\n}\n\nfn main() {\n    let p = Punkt(x: 4)\n    print(hils(\"a\", p.lengde()))\n}\n";

fn program(name: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("varde-dap-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.varde");
    std::fs::write(&file, SRC).unwrap();
    let path = file.to_str().unwrap().to_string();
    (dir, path)
}

/// A client that numbers its requests.
struct Client {
    adapter: Adapter,
    seq: i64,
}

impl Client {
    fn new() -> Client {
        Client {
            adapter: Adapter::new(Lang::English),
            seq: 0,
        }
    }

    /// Sends a request; everything the adapter answers with.
    fn ask(&mut self, command: &str, arguments: &str) -> Vec<Json> {
        self.seq += 1;
        let text = format!(
            "{{\"seq\":{},\"type\":\"request\",\"command\":\"{command}\",\"arguments\":{arguments}}}",
            self.seq
        );
        self.adapter.handle(&Json::parse(&text).unwrap())
    }

    fn ok(&mut self, command: &str, arguments: &str) -> Json {
        let replies = self.ask(command, arguments);
        let r = &replies[0];
        assert_eq!(
            r.get("type").and_then(Json::str),
            Some("response"),
            "{}",
            r.write()
        );
        assert_eq!(
            r.get("success").and_then(Json::as_bool),
            Some(true),
            "{}",
            r.write()
        );
        assert_eq!(r.get("request_seq").and_then(Json::int), Some(self.seq));
        r.get("body").cloned().unwrap()
    }
}

fn kinds(replies: &[Json]) -> Vec<String> {
    replies
        .iter()
        .map(|r| {
            r.get("event")
                .or(r.get("command"))
                .and_then(Json::str)
                .unwrap()
                .to_string()
        })
        .collect()
}

fn stack(c: &mut Client) -> Vec<(String, i64)> {
    let body = c.ok("stackTrace", "{\"threadId\":1}");
    body.get("stackFrames")
        .and_then(Json::arr)
        .unwrap()
        .iter()
        .map(|f| {
            (
                f.get("name").and_then(Json::str).unwrap().to_string(),
                f.get("line").and_then(Json::int).unwrap(),
            )
        })
        .collect()
}

fn variables(c: &mut Client, frame: i64) -> Vec<(String, String)> {
    let scopes = c.ok("scopes", &format!("{{\"frameId\":{frame}}}"));
    let reference = scopes.get("scopes").and_then(Json::arr).unwrap()[0]
        .get("variablesReference")
        .and_then(Json::int)
        .unwrap();
    let body = c.ok(
        "variables",
        &format!("{{\"variablesReference\":{reference}}}"),
    );
    body.get("variables")
        .and_then(Json::arr)
        .unwrap()
        .iter()
        .map(|v| {
            (
                v.get("name").and_then(Json::str).unwrap().to_string(),
                v.get("value").and_then(Json::str).unwrap().to_string(),
            )
        })
        .collect()
}

fn launch(c: &mut Client, path: &str, lines: &str) {
    let init = c.ask("initialize", "{\"adapterID\":\"varde\"}");
    assert_eq!(kinds(&init), ["initialize", "initialized"]);
    c.ok(
        "launch",
        &format!("{{\"program\":{}}}", Json::Str(path.into()).write()),
    );
    let set = c.ok(
        "setBreakpoints",
        &format!("{{\"source\":{{\"path\":\"x\"}},\"breakpoints\":{lines}}}"),
    );
    let _ = set;
}

/// The scenario of `varde debug` (V12.8) gives the same answers over DAP.
#[test]
fn a_breakpoint_a_stack_the_values_and_the_steps() {
    let (dir, path) = program("scenario");
    let mut c = Client::new();
    launch(&mut c, &path, "[{\"line\":6},{\"line\":2}]");
    // The second line holds no function.
    let set = c.ok(
        "setBreakpoints",
        "{\"source\":{\"path\":\"x\"},\"breakpoints\":[{\"line\":6},{\"line\":2}]}",
    );
    let marks: Vec<_> = set
        .get("breakpoints")
        .and_then(Json::arr)
        .unwrap()
        .iter()
        .map(|b| b.get("verified").and_then(Json::as_bool).unwrap())
        .collect();
    assert_eq!(marks, [true, false]);

    let started = c.ask("configurationDone", "{}");
    assert_eq!(kinds(&started), ["configurationDone", "stopped"]);
    let stopped = started[1].get("body").unwrap();
    assert_eq!(
        stopped.get("reason").and_then(Json::str),
        Some("breakpoint")
    );
    assert_eq!(stopped.get("threadId").and_then(Json::int), Some(1));

    let threads = c.ok("threads", "{}");
    assert_eq!(threads.get("threads").and_then(Json::arr).unwrap().len(), 1);
    assert_eq!(
        stack(&mut c),
        [("hils".to_string(), 6), ("main".to_string(), 10)]
    );
    let vars = variables(&mut c, 0);
    assert_eq!(vars[0].0, "navn");
    assert_eq!((vars[1].0.as_str(), vars[1].1.as_str()), ("alder", "8"));
    // The caller's frame has its own values.
    assert!(!variables(&mut c, 1).is_empty());

    let out = c.ask("stepOut", "{\"threadId\":1}");
    assert_eq!(kinds(&out), ["stepOut", "stopped"]);
    assert_eq!(
        out[1]
            .get("body")
            .and_then(|b| b.get("reason"))
            .and_then(Json::str),
        Some("step")
    );
    assert_eq!(stack(&mut c), [("main".to_string(), 10)]);

    // Running on prints the line and ends the program.
    let end = c.ask("continue", "{\"threadId\":1}");
    assert_eq!(kinds(&end), ["continue", "output", "terminated"]);
    let printed = end[1]
        .get("body")
        .and_then(|b| b.get("output"))
        .and_then(Json::str);
    assert_eq!(printed, Some("Hei a 8\n"));
    assert_eq!(stack(&mut c), []);
    let bye = c.ask("disconnect", "{}");
    assert_eq!(kinds(&bye), ["disconnect"]);
    assert!(c.adapter.exit);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn step_in_and_next_move_from_function_to_function() {
    let (dir, path) = program("steps");
    let mut c = Client::new();
    launch(&mut c, &path, "[{\"line\":10}]");
    c.ask("configurationDone", "{}");
    assert_eq!(stack(&mut c), [("main".to_string(), 10)]);
    c.ask("stepIn", "{\"threadId\":1}");
    assert_eq!(stack(&mut c)[0].0, "lengde");
    c.ask("stepIn", "{\"threadId\":1}");
    assert_eq!(stack(&mut c)[0].0, "hils");
    let back = c.ask("next", "{\"threadId\":1}");
    assert_eq!(kinds(&back), ["next", "stopped"]);
    assert_eq!(stack(&mut c), [("main".to_string(), 10)]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_trap_ends_the_program_with_a_message() {
    let dir = std::env::temp_dir().join(format!("varde-dap-trap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.varde");
    std::fs::write(&file, "fn hent(i: Int) -> Int {\n    let a = [1, 2, 3]\n    a[i]\n}\nfn main() {\n    print(\"\\(hent(7))\")\n}\n").unwrap();
    let mut c = Client::new();
    launch(&mut c, file.to_str().unwrap(), "[{\"line\":1}]");
    c.ask("configurationDone", "{}");
    let end = c.ask("continue", "{}");
    assert_eq!(kinds(&end), ["continue", "output", "terminated"]);
    let body = end[1].get("body").unwrap();
    assert_eq!(body.get("category").and_then(Json::str), Some("stderr"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn bad_requests_get_an_error_response() {
    let mut c = Client::new();
    let r = c.ask("evaluate", "{}");
    assert_eq!(r[0].get("success").and_then(Json::as_bool), Some(false));
    assert!(
        r[0].get("message")
            .and_then(Json::str)
            .unwrap()
            .contains("evaluate")
    );
    let r = c.ask("launch", "{\"program\":\"/no/such/file.varde\"}");
    assert_eq!(r[0].get("success").and_then(Json::as_bool), Some(false));
    // Without a launched program nothing runs and nothing fails.
    assert_eq!(
        kinds(&c.ask("configurationDone", "{}")),
        ["configurationDone"]
    );
    assert_eq!(kinds(&c.ask("continue", "{}")), ["continue"]);
    // A program that does not compile is refused at launch.
    let dir = std::env::temp_dir().join(format!("varde-dap-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("b.varde");
    std::fs::write(&file, "fn main() { let x: Int = \"a\" }\n").unwrap();
    let r = c.ask(
        "launch",
        &format!(
            "{{\"program\":{}}}",
            Json::Str(file.to_str().unwrap().into()).write()
        ),
    );
    assert_eq!(r[0].get("success").and_then(Json::as_bool), Some(false));
    std::fs::remove_dir_all(&dir).ok();
}

fn frame(body: &str) -> Vec<u8> {
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

/// The real command: Content-Length framing on stdin and stdout.
#[test]
fn the_dap_command_speaks_the_protocol_on_stdio() {
    let (dir, path) = program("stdio");
    let mut child = Command::new(env!("CARGO_BIN_EXE_varde"))
        .arg("dap")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let program = Json::Str(path).write();
    let requests = [
        "{\"seq\":1,\"type\":\"request\",\"command\":\"initialize\",\"arguments\":{}}".to_string(),
        format!("{{\"seq\":2,\"type\":\"request\",\"command\":\"launch\",\"arguments\":{{\"program\":{program}}}}}"),
        "{\"seq\":3,\"type\":\"request\",\"command\":\"setBreakpoints\",\"arguments\":{\"breakpoints\":[{\"line\":6}]}}".to_string(),
        "{\"seq\":4,\"type\":\"request\",\"command\":\"configurationDone\"}".to_string(),
        "{\"seq\":5,\"type\":\"request\",\"command\":\"stackTrace\",\"arguments\":{}}".to_string(),
        "{\"seq\":6,\"type\":\"request\",\"command\":\"disconnect\"}".to_string(),
    ];
    let writer = std::thread::spawn(move || {
        for r in &requests {
            stdin.write_all(&frame(r)).unwrap();
        }
    });
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    writer.join().unwrap();
    assert!(child.wait().unwrap().success());
    assert!(out.contains("\"event\":\"initialized\""), "{out}");
    assert!(out.contains("\"event\":\"stopped\""), "{out}");
    assert!(out.contains("\"name\":\"hils\""), "{out}");
    std::fs::remove_dir_all(&dir).ok();
}
