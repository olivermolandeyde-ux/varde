// SPDX-License-Identifier: Apache-2.0
use std::path::Path;
use std::process::ExitCode;
use varde_syntax::Lang;
use varde_syntax::fmt::Keywords;

const USAGE: &str = "\
usage: varde [--lang en|no] build <file.varde> [-o <out.wasm>]
       varde [--lang en|no] run <file.varde>
       varde [--lang en|no] check <file.varde>...
       varde [--lang en|no] fmt [--check] [--norsk | --english] <file.varde>...

VARDE_LANG=no gives Norwegian messages.";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut lang = match std::env::var("VARDE_LANG").as_deref() {
        Ok("no" | "nb" | "norsk") => Lang::Norwegian,
        _ => Lang::English,
    };
    if let Some(at) = args.iter().position(|a| a == "--lang") {
        lang = match args.get(at + 1).map(String::as_str) {
            Some("no" | "nb" | "norsk") => Lang::Norwegian,
            Some("en" | "english") => Lang::English,
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::FAILURE;
            }
        };
        args.drain(at..at + 2);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["build", file] => build(file, &Path::new(file).with_extension("wasm"), lang),
        ["build", file, "-o", out] => build(file, Path::new(out), lang),
        ["run", file] => run(file, lang),
        ["check", files @ ..] if !files.is_empty() => check(files, lang),
        ["fmt", rest @ ..] => fmt(rest, lang),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprint!("{message}");
            if !message.ends_with('\n') {
                eprintln!();
            }
            ExitCode::FAILURE
        }
    }
}

fn compile_file(file: &str, lang: Lang) -> Result<Vec<u8>, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    varde_cli::compile(&src).map_err(|errors| {
        let reports: Vec<String> = errors.iter().map(|d| d.report(file, &src, lang)).collect();
        reports.join("\n")
    })
}

fn build(file: &str, out: &Path, lang: Lang) -> Result<(), String> {
    let wasm = compile_file(file, lang)?;
    std::fs::write(out, wasm).map_err(|e| format!("{}: {e}", out.display()))
}

fn run(file: &str, lang: Lang) -> Result<(), String> {
    let wasm = compile_file(file, lang)?;
    // What the program printed before a trap is part of the story.
    let (before_trap, result) = varde_host_mock::run_logged(&wasm, varde_host_mock::FUEL);
    print!("{before_trap}");
    print!("{}", result?.log);
    Ok(())
}

fn check(files: &[&str], lang: Lang) -> Result<(), String> {
    let mut reports = String::new();
    for file in files {
        let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        for d in varde_cli::check(&src).err().unwrap_or_default() {
            reports.push_str(&d.report(file, &src, lang));
            reports.push('\n');
        }
    }
    if reports.is_empty() {
        Ok(())
    } else {
        Err(reports)
    }
}

fn fmt(args: &[&str], lang: Lang) -> Result<(), String> {
    let mut check_only = false;
    let mut keywords = Keywords::Keep;
    let mut files = Vec::new();
    for arg in args {
        let mode = match *arg {
            "--norsk" => Some(Keywords::Norwegian),
            "--english" => Some(Keywords::English),
            _ => None,
        };
        if let Some(mode) = mode {
            if keywords != Keywords::Keep && keywords != mode {
                return Err(format!(
                    "--norsk and --english cannot be used together\n\n{USAGE}"
                ));
            }
            keywords = mode;
            continue;
        }
        match *arg {
            "--check" => check_only = true,
            flag if flag.starts_with('-') => return Err(USAGE.to_string()),
            file => files.push(file),
        }
    }
    if files.is_empty() {
        return Err(USAGE.to_string());
    }
    let mut problems = String::new();
    for file in files {
        let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        match varde_syntax::fmt::format(&src, keywords) {
            Err(errors) => {
                for d in errors {
                    problems.push_str(&d.report(file, &src, lang));
                    problems.push('\n');
                }
            }
            Ok(out) if out == src => {}
            Ok(_) if check_only => {
                let message = match lang {
                    Lang::English => "is not formatted; run: varde fmt",
                    Lang::Norwegian => "er ikke formatert; kjør: varde fmt",
                };
                problems.push_str(&format!("{file}: {message} {file}\n"));
            }
            Ok(out) => std::fs::write(file, out).map_err(|e| format!("{file}: {e}"))?,
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}
