// SPDX-License-Identifier: LicenseRef-VTL-1.0
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use varde_syntax::Lang;
use varde_syntax::fmt::Keywords;

const USAGE: &str = "\
usage: varde [--lang en|no] build <file.varde> [--unit NAME] [--debug] [-o <out.wasm>]
       varde [--lang en|no] run <file.varde>
       varde [--lang en|no] check [--json] <file.varde or folder>...
       varde [--lang en|no] fmt [--check] [--norsk | --english] <file.varde or folder>...
       varde [--lang en|no] pkg <file.varde> [--unit NAME] [-o <out.tindrapp>] [--check]
       varde [--lang en|no] install [dir]                              (resolve dependencies, write varde.pakker.lock)
       varde [--lang en|no] update [name...]                           (let locked packages move to newer versions)
       varde [--lang en|no] add <name> [requirement | --path dir]      (put a dependency in varde.pkg)
       varde [--lang en|no] tree [dir]
       varde [--lang en|no] publish [dir] --register <dir>
       (build and run take --register <dir> and --locked for packages with a varde.pkg)
       varde [--lang en|no] profile <file.varde> [--top N]
       varde [--lang en|no] dap                                        (debug adapter protocol on stdio)
       varde [--lang en|no] debug <file.varde> [--script <file>]   (commands from the file, or from stdin)
       varde [--lang en|no] lsp
       varde bootstrap [-o <dir>]   (from the repository root: stage1, stage2 and stage3 of the compiler)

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
    // `--unit NAME` picks the app or service to build from a file with several.
    let mut unit: Option<String> = None;
    if let Some(at) = args.iter().position(|a| a == "--unit") {
        unit = args.get(at + 1).cloned();
        if unit.is_none() {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
        args.drain(at..at + 2);
    }
    let unit = unit.as_deref();
    // `--register DIR` and `--locked` are for packages with dependencies.
    let mut register: Option<String> = None;
    if let Some(at) = args.iter().position(|a| a == "--register") {
        register = args.get(at + 1).filter(|v| !v.starts_with("--")).cloned();
        if register.is_none() {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
        args.drain(at..at + 2);
    }
    let locked = args.iter().any(|a| a == "--locked");
    args.retain(|a| a != "--locked");
    let opts = varde_cli::deps::Options {
        locked,
        ..Default::default()
    }
    .with_register(register.as_deref());
    // `--debug` adds the `varde.debug` section (function names and places).
    let debug = args.iter().any(|a| a == "--debug");
    if debug {
        if args.first().map(String::as_str) != Some("build") {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
        args.retain(|a| a != "--debug");
    }
    // `--check` verifies an existing lock instead of writing a package. It
    // belongs to `pkg`; `fmt --check` keeps its own meaning.
    let check_only =
        args.first().is_some_and(|a| a == "pkg") && args.iter().any(|a| a == "--check");
    if check_only {
        args.retain(|a| a != "--check");
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["build", file] => build(file, &default_out(file), lang, unit, debug, &opts),
        ["build", file, "-o", out] => build(file, Path::new(out), lang, unit, debug, &opts),
        ["run", file] => run(file, lang, unit, &opts),
        ["install"] => install(".", lang, &opts, None),
        ["install", dir] => install(dir, lang, &opts, None),
        ["update", names @ ..] => install(".", lang, &opts, Some(names)),
        ["tree"] => tree(".", lang, &opts),
        ["tree", dir] => tree(dir, lang, &opts),
        ["add", name, "--path", dir] => add(
            name,
            varde_cli::deps::Add::Path((*dir).to_string()),
            lang,
            &opts,
        ),
        ["add", name] => add(name, varde_cli::deps::Add::Requirement(None), lang, &opts),
        ["add", name, req] => add(
            name,
            varde_cli::deps::Add::Requirement(Some((*req).to_string())),
            lang,
            &opts,
        ),
        ["publish"] => publish(".", lang, &opts),
        ["publish", dir] => publish(dir, lang, &opts),
        ["check", rest @ ..] if !rest.is_empty() => check(rest, lang),
        ["fmt", rest @ ..] => fmt(rest, lang),
        ["pkg", file] if check_only => pkg_check(file, lang, unit),
        ["pkg", file] => pkg(
            file,
            &Path::new(file).with_extension("tindrapp"),
            lang,
            unit,
        ),
        ["pkg", file, "-o", out] => pkg(file, Path::new(out), lang, unit),
        ["profile", file] => profile(file, None, lang),
        ["profile", file, "--top", n] => match n.parse() {
            Ok(n) => profile(file, Some(n), lang),
            Err(_) => Err(USAGE.to_string()),
        },
        ["debug", file] => debug_session(file, None, lang),
        ["debug", file, "--script", script] => debug_session(file, Some(script), lang),
        ["lsp"] => varde_cli::lsp::serve_stdio(lang),
        ["dap"] => varde_cli::dap::serve_stdio(lang),
        ["bootstrap"] => bootstrap(Path::new("target/bootstrap")),
        ["bootstrap", "-o", out] => bootstrap(Path::new(out)),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprint!("{message}");
            if !message.is_empty() && !message.ends_with('\n') {
                eprintln!();
            }
            ExitCode::FAILURE
        }
    }
}

/// V10.7: stage1 (built by Rust), stage2 (built by stage1 running on
/// `varde-wasm`) and stage3 (built by stage2); stage2 and stage3 must be the
/// same bytes. Run from the root of the repository.
fn bootstrap(work: &Path) -> Result<(), String> {
    let harness = varde_cli::bootstrap::Harness::for_repo(Path::new("."), work)?;
    let report = harness.bootstrap()?;
    for (artifact, seconds) in report.stages.iter().zip(&report.seconds) {
        println!(
            "{}: {} bytes, {seconds:.0} s ({})",
            artifact.stage.name(),
            artifact.bytes,
            artifact.path.display()
        );
    }
    println!(
        "memory of the compiler when it made stage2 and stage3: {:?} pages of 64 KiB",
        report.pages
    );
    println!("stage1, stage2 and stage3 are identical");
    Ok(())
}

fn compile_file(
    file: &str,
    lang: Lang,
    unit: Option<&str>,
    opts: &varde_cli::deps::Options,
) -> Result<Vec<u8>, String> {
    if Path::new(file).is_dir() {
        return compile_package(file, lang, unit, opts);
    }
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    varde_cli::compile_unit(&src, unit).map_err(|errors| {
        let reports: Vec<String> = errors.iter().map(|d| d.report(file, &src, lang)).collect();
        reports.join("\n")
    })
}

/// Where `build` writes when `-o` is not given: next to a file, and inside
/// a folder under the package's name.
fn default_out(file: &str) -> PathBuf {
    let path = Path::new(file);
    if !path.is_dir() {
        return path.with_extension("wasm");
    }
    let name = std::fs::read_to_string(path.join("varde.pkg"))
        .ok()
        .and_then(|text| varde_cli::manifest::parse(&text).ok())
        .map(|m| m.name)
        .or_else(|| {
            std::fs::canonicalize(path)
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        })
        .unwrap_or_else(|| "package".to_string());
    path.join(format!("{name}.wasm"))
}

/// A folder: with a `varde.pkg` it is built with its dependencies (V13).
fn compile_package(
    dir: &str,
    lang: Lang,
    unit: Option<&str>,
    opts: &varde_cli::deps::Options,
) -> Result<Vec<u8>, String> {
    let root = Path::new(dir);
    if varde_cli::deps::has_manifest(root) {
        varde_cli::deps::compile(root, unit, opts, lang).map_err(|errors| errors.join("\n"))
    } else {
        varde_cli::package::compile(root, unit).map_err(|errors| errors.join("\n"))
    }
}

fn build(
    file: &str,
    out: &Path,
    lang: Lang,
    unit: Option<&str>,
    debug: bool,
    opts: &varde_cli::deps::Options,
) -> Result<(), String> {
    let wasm = if Path::new(file).is_dir() {
        if debug {
            return Err("--debug builds one file, not a package directory".to_string());
        }
        compile_package(file, lang, unit, opts)?
    } else if debug {
        let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        varde_cli::compile_debug(&src, unit).map_err(|errors| {
            let reports: Vec<String> = errors.iter().map(|d| d.report(file, &src, lang)).collect();
            reports.join("\n")
        })?
    } else {
        compile_file(file, lang, unit, opts)?
    };
    std::fs::write(out, wasm).map_err(|e| format!("{}: {e}", out.display()))
}

fn debug_session(file: &str, script: Option<&str>, lang: Lang) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let name = Path::new(file)
        .file_name()
        .map_or_else(|| file.to_string(), |n| n.to_string_lossy().into_owned());
    let mut session = varde_cli::debug::Session::new(&src, &name).map_err(|errors| {
        let reports: Vec<String> = errors.iter().map(|d| d.report(file, &src, lang)).collect();
        reports.join("\n")
    })?;
    let commands: Box<dyn BufRead> = match script {
        Some(path) => Box::new(std::io::BufReader::new(
            std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?,
        )),
        None => Box::new(std::io::stdin().lock()),
    };
    for line in commands.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let (text, quit) = session.command(&line, lang);
        print!("{text}");
        std::io::stdout().flush().ok();
        if quit {
            break;
        }
    }
    Ok(())
}

fn profile(file: &str, top: Option<usize>, lang: Lang) -> Result<(), String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let report = varde_cli::profile::run(&src).map_err(|errors| {
        let reports: Vec<String> = errors.iter().map(|d| d.report(file, &src, lang)).collect();
        reports.join("\n")
    })?;
    // What the program printed goes first, as `varde run` would show it.
    print!("{}", report.log);
    print!("{}", varde_cli::profile::render(&report, lang, top));
    Ok(())
}

fn run(
    file: &str,
    lang: Lang,
    unit: Option<&str>,
    opts: &varde_cli::deps::Options,
) -> Result<(), String> {
    let wasm = compile_file(file, lang, unit, opts)?;
    // What the program printed before a trap is part of the story.
    let (before_trap, result) = varde_host_mock::run_logged(&wasm, varde_host_mock::FUEL);
    print!("{before_trap}");
    print!("{}", result?.log);
    Ok(())
}

/// `varde install [dir]` and `varde update [names]`: resolve, check the
/// checksums and write `varde.pakker.lock`.
fn install(
    dir: &str,
    lang: Lang,
    opts: &varde_cli::deps::Options,
    update: Option<&[&str]>,
) -> Result<(), String> {
    let mut opts = opts.clone();
    opts.update = update.map(|names| names.iter().map(|n| n.to_string()).collect());
    let (resolution, _) =
        varde_cli::deps::install(Path::new(dir), &opts).map_err(|m| m.text(lang))?;
    for line in varde_cli::deps::describe(&resolution) {
        println!("{line}");
    }
    Ok(())
}

fn tree(dir: &str, lang: Lang, opts: &varde_cli::deps::Options) -> Result<(), String> {
    // `tree` only looks: it never writes the lock file.
    let mut opts = opts.clone();
    opts.dry = true;
    let (resolution, _) =
        varde_cli::deps::install(Path::new(dir), &opts).map_err(|m| m.text(lang))?;
    print!("{}", varde_cli::deps::tree(&resolution));
    Ok(())
}

fn add(
    name: &str,
    what: varde_cli::deps::Add,
    lang: Lang,
    opts: &varde_cli::deps::Options,
) -> Result<(), String> {
    let line = varde_cli::deps::add(Path::new("."), name, &what, opts).map_err(|m| m.text(lang))?;
    println!("{line}");
    Ok(())
}

fn publish(dir: &str, lang: Lang, opts: &varde_cli::deps::Options) -> Result<(), String> {
    let register = opts.register.as_deref().ok_or_else(|| match lang {
        Lang::English => "publish needs a register: --register DIR or VARDE_REGISTER".to_string(),
        Lang::Norwegian => {
            "publish trenger et register: --register MAPPE eller VARDE_REGISTER".to_string()
        }
    })?;
    let p = varde_cli::registry::publish(register, Path::new(dir)).map_err(|m| m.text(lang))?;
    println!("{} {} {}", p.name, p.version, p.checksum);
    Ok(())
}

/// `varde check [--json] <file or folder>...`: type-checks every file; with
/// `--json` the diagnostics are one JSON array on stdout (V12.11).
fn check(args: &[&str], lang: Lang) -> Result<(), String> {
    let json = args.contains(&"--json");
    let paths: Vec<&str> = args.iter().copied().filter(|a| *a != "--json").collect();
    if paths.is_empty() || paths.iter().any(|p| p.starts_with('-')) {
        return Err(USAGE.to_string());
    }
    let files = varde_cli::expand_sources(&paths)?;
    if files.is_empty() {
        eprintln!("no .varde files found");
    }
    let mut reports = String::new();
    let mut found = Vec::new();
    for file in &files {
        let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        for d in varde_cli::check(&src).err().unwrap_or_default() {
            if json {
                let (line, column) = varde_syntax::line_col(&src, d.span.start);
                found.push(varde_cli::json::Json::Obj(vec![
                    ("file".into(), varde_cli::json::Json::Str(file.clone())),
                    ("line".into(), varde_cli::json::Json::Num(line as f64)),
                    ("column".into(), varde_cli::json::Json::Num(column as f64)),
                    (
                        "code".into(),
                        varde_cli::json::Json::Str(d.code().to_string()),
                    ),
                    ("message".into(), varde_cli::json::Json::Str(d.text(lang))),
                ]));
            } else {
                reports.push_str(&d.report(file, &src, lang));
                reports.push('\n');
            }
        }
    }
    if json {
        println!("{}", varde_cli::json::Json::Arr(found.clone()).write());
        // The array is the report; the exit code says whether it is empty.
        return if found.is_empty() {
            Ok(())
        } else {
            Err(String::new())
        };
    }
    if reports.is_empty() {
        Ok(())
    } else {
        Err(reports)
    }
}

/// Builds a `.tindrapp` and writes `varde.lock` next to the source.
fn pkg(file: &str, out: &Path, lang: Lang, unit: Option<&str>) -> Result<(), String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let wasm = varde_cli::compile_unit(&src, unit).map_err(|errors| {
        errors
            .iter()
            .map(|d| d.report(file, &src, lang))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let package = varde_cli::pkg::assemble(&src, file, &wasm, unit)?;
    std::fs::write(out, &package.bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    let lock = Path::new(file)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("varde.lock");
    std::fs::write(&lock, &package.lock).map_err(|e| format!("{}: {e}", lock.display()))
}

/// Verifies that `varde.lock` still describes this source and its module.
fn pkg_check(file: &str, lang: Lang, unit: Option<&str>) -> Result<(), String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let wasm = varde_cli::compile_unit(&src, unit).map_err(|errors| {
        errors
            .iter()
            .map(|d| d.report(file, &src, lang))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let package = varde_cli::pkg::assemble(&src, file, &wasm, unit)?;
    let lock = Path::new(file)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("varde.lock");
    let existing =
        std::fs::read_to_string(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    varde_cli::pkg::check_lock(&existing, &package)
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
    let files = varde_cli::expand_sources(&files)?;
    let mut problems = String::new();
    for file in &files {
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
