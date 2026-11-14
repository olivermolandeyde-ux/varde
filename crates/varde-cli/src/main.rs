// SPDX-License-Identifier: Apache-2.0
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str =
    "usage: varde build <file.varde> [-o <out.wasm>]\n       varde run <file.varde>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["build", file] => build(file, &Path::new(file).with_extension("wasm")),
        ["build", file, "-o", out] => build(file, Path::new(out)),
        ["run", file] => run(file),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn compile_file(file: &str) -> Result<Vec<u8>, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    varde_cli::compile(&src).map_err(|errors| {
        let lines: Vec<String> = errors.iter().map(|d| d.render(file, &src)).collect();
        lines.join("\n")
    })
}

fn build(file: &str, out: &Path) -> Result<(), String> {
    let wasm = compile_file(file)?;
    std::fs::write(out, wasm).map_err(|e| format!("{}: {e}", out.display()))
}

fn run(file: &str) -> Result<(), String> {
    let output = varde_host_mock::run(&compile_file(file)?)?;
    print!("{}", output.log);
    Ok(())
}
