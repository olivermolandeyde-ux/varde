// SPDX-License-Identifier: Apache-2.0
use std::path::Path;
use std::process::ExitCode;
use varde_syntax::Lang;

const USAGE: &str =
    "usage: varde build <file.varde> [-o <out.wasm>]\n       varde run <file.varde>";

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
    let output = varde_host_mock::run(&compile_file(file, lang)?)?;
    print!("{}", output.log);
    Ok(())
}
