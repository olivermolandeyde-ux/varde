// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V12.8: `varde debug`.

use varde_cli::debug::script;
use varde_syntax::Lang;

const SRC: &str = "struct Punkt {\n    var x: Int\n    fn lengde() -> Int { x * 2 }\n}\n\nfn hils(navn: String, alder: Int) -> String {\n    \"Hei \\(navn) \\(alder)\"\n}\n\nfn ubrukt() -> Int { 3 }\n\nfn main() {\n    let p = Punkt(x: 4)\n    print(hils(\"a\", p.lengde()))\n}\n";

fn run(commands: &str, lang: Lang) -> String {
    script(SRC, "a.varde", commands, lang).unwrap()
}

/// The address of a string depends on the runtime's layout, not on the
/// debugger.
fn without_addresses(text: &str) -> String {
    text.lines()
        .map(|l| {
            if l.starts_with("navn = ") {
                "navn = <address> (i32)".to_string()
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn a_breakpoint_a_stack_and_the_values_of_the_parameters() {
    let out = run(
        "break hils\nbreak 99\nrun\nbt\nlocals\nfinish\nbt\ncontinue\ncontinue\n",
        Lang::English,
    );
    let want = "\
> break hils
breakpoint 1 at hils (line 6)
> break 99
no function '99' (the program's functions: main, lengde, hils)
> run
stopped: entered hils (a.varde:6:1)
> bt
#0 hils (a.varde:6:1)
#1 main (a.varde:12:1)
> locals
navn = <address> (i32)
alder = 8
local 2 = 0 (i32)
local 3 = 0 (i32)
local 4 = 0 (i32)
local 5 = 0 (i32)
local 6 = 0 (i32)
local 7 = 0 (i32)
> finish
stopped: back in main (a.varde:12:1)
> bt
#0 main (a.varde:12:1)
> continue
out: Hei a 8
the program has ended
> continue
the program has ended
";
    assert_eq!(without_addresses(&out), want);
}

#[test]
fn a_breakpoint_on_a_line_and_a_method_with_self() {
    let out = run("break 3\nrun\nlocals\nbt\n", Lang::English);
    assert!(out.contains("breakpoint 1 at lengde (line 3)"), "{out}");
    assert!(
        out.contains("stopped: entered lengde (a.varde:3:8)"),
        "{out}"
    );
    // The receiver is the first value of a method.
    assert!(out.contains("\nself = "), "{out}");
    assert!(
        out.contains("#0 lengde (a.varde:3:8)\n#1 main (a.varde:12:1)"),
        "{out}"
    );
}

#[test]
fn step_goes_into_next_goes_over_and_finish_goes_out() {
    let out = run(
        "break main\nrun\nstep\nbt\nstep\nnext\nbt\nnext\n",
        Lang::English,
    );
    let want = "\
> break main
breakpoint 1 at main (line 12)
> run
stopped: entered main (a.varde:12:1)
> step
stopped: entered lengde (a.varde:3:8)
> bt
#0 lengde (a.varde:3:8)
#1 main (a.varde:12:1)
> step
stopped: entered hils (a.varde:6:1)
> next
stopped: back in main (a.varde:12:1)
> bt
#0 main (a.varde:12:1)
> next
out: Hei a 8
the program has ended
";
    assert_eq!(out, want);
    // `next` in `main` skips the calls below it.
    let over = run("break main\nrun\nnext\n", Lang::English);
    assert!(
        over.ends_with("out: Hei a 8\nthe program has ended\n"),
        "{over}"
    );
    assert!(!over.contains("lengde"), "{over}");
}

#[test]
fn the_commands_and_messages_exist_in_norwegian() {
    let out = run(
        "bryt hils\nkjør\nspor\nfortsett\nfortsett\nxyz\n",
        Lang::Norwegian,
    );
    assert!(out.contains("stoppunkt 1 ved hils (linje 6)"), "{out}");
    assert!(out.contains("stoppet: inne i hils (a.varde:6:1)"), "{out}");
    assert!(out.contains("#1 main (a.varde:12:1)"), "{out}");
    assert_eq!(out.matches("programmet er ferdig").count(), 2, "{out}");
    assert!(out.contains("ukjent kommando 'xyz'"), "{out}");
    let early = run("fortsett\n", Lang::Norwegian);
    assert!(early.contains("bruk 'run' først"), "{early}");
}

#[test]
fn a_trap_is_reported_and_the_output_before_it_is_kept() {
    let src = "fn hent(i: Int) -> Int {\n    let a = [1, 2, 3]\n    a[i]\n}\nfn main() {\n    print(\"før\")\n    print(\"\\(hent(7))\")\n}\n";
    let out = script(
        src,
        "t.varde",
        "break hent\nrun\nlocals\ncontinue\nbt\n",
        Lang::English,
    )
    .unwrap();
    assert!(out.contains("stopped: entered hent (t.varde:1:1)"), "{out}");
    assert!(out.contains("i = 7"), "{out}");
    assert!(out.contains("out: før"), "{out}");
    assert!(out.contains("the program stopped with: "), "{out}");
}

/// The debugger must not change what a program does: without a breakpoint
/// the run ends with the same output as `varde run`.
#[test]
fn a_run_without_breakpoints_prints_what_the_program_prints() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut compared = 0;
    for dir in ["examples", "tests/run"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        names.sort();
        for path in names {
            let src = std::fs::read_to_string(&path).unwrap();
            let Ok(plain) = varde_cli::compile(&src) else {
                continue;
            };
            let (log, result) = varde_host_mock::run_logged(&plain, varde_host_mock::FUEL);
            let Ok(want) = result.map(|o| o.log) else {
                let _ = log;
                continue;
            };
            let out = script(&src, "p.varde", "run\n", Lang::English).unwrap();
            let shown: String = out
                .lines()
                .filter_map(|l| l.strip_prefix("out: "))
                .map(|l| format!("{l}\n"))
                .collect();
            assert_eq!(shown, want, "{}", path.display());
            assert!(
                out.ends_with("the program has ended\n") || src.contains("app "),
                "{}: {out}",
                path.display()
            );
            compared += 1;
        }
    }
    assert!(compared >= 50, "only {compared} programs");
}

#[test]
fn the_command_reads_commands_from_a_script_file_or_stdin() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("varde-dbgcmd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.varde");
    std::fs::write(&file, SRC).unwrap();
    let commands = dir.join("cmds");
    std::fs::write(&commands, "break hils\nrun\nbt\nquit\nbt\n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args([
            "debug",
            file.to_str().unwrap(),
            "--script",
            commands.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    // `quit` ends the session: the last `bt` is not run.
    assert_eq!(text.matches("#0 hils").count(), 1, "{text}");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(["debug", file.to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"break main\nrun\nbt\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("#0 main (a.varde:12:1)"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_breakpoint_stops_in_a_function_called_through_the_standard_library() {
    let src = "fn dobbel(x: Int) -> Int { x * 2 }\n\nfn main() {\n    let a = [1, 2].map { x in dobbel(x) }\n    print(\"\\(a.antall())\")\n}\n";
    let out = script(
        src,
        "m.varde",
        "break dobbel\nrun\nnext\nnext\nnext\nbt\n",
        Lang::English,
    )
    .unwrap();
    let want = "\
> break dobbel
breakpoint 1 at dobbel (line 1)
> run
stopped: entered dobbel (m.varde:1:1)
> next
stopped: back in main (m.varde:3:1)
> next
stopped: entered dobbel (m.varde:1:1)
> next
stopped: back in main (m.varde:3:1)
> bt
#0 main (m.varde:3:1)
";
    assert_eq!(out, want);
}
