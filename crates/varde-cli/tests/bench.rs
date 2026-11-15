// SPDX-License-Identifier: Apache-2.0
//! Compile-speed benchmark for goal 6: 100 000 lines in under 5 s.
//! Ignored by default; `just bench` runs it in release mode.

use std::fmt::Write;
use std::time::Instant;

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn compile_100k_lines() {
    let mut src = String::from("fn main() {\n");
    for i in 0..10_000 {
        writeln!(src, "    f{i}()").unwrap();
    }
    src.push_str("}\n");
    for i in 0..10_000 {
        // 9 lines per function, so with the calls above this is 100 002 lines.
        writeln!(src, "fn f{i}() {{").unwrap();
        for line in 0..7 {
            writeln!(src, "    print(\"funksjon {i} linje {line} æøå\")").unwrap();
        }
        src.push_str("}\n");
    }
    let lines = src.lines().count();
    assert!(lines >= 100_000);

    let start = Instant::now();
    let wasm = varde_cli::compile(&src).unwrap();
    let elapsed = start.elapsed();
    println!(
        "bench: compiled {lines} lines to {} bytes in {elapsed:.2?}",
        wasm.len()
    );
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn parse_100k_lines_of_the_full_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut src = String::new();
    // Repeat the examples (minus imports and directives, which must come
    // first in a file) until the file is 100 000 lines long.
    while src.lines().count() < 100_000 {
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "varde") {
                continue;
            }
            let text = std::fs::read_to_string(path).unwrap();
            if text.contains("#språk") {
                continue;
            }
            for line in text.lines().filter(|l| !l.starts_with("import ")) {
                src.push_str(line);
                src.push('\n');
            }
        }
    }
    let lines = src.lines().count();
    let start = Instant::now();
    let file = varde_syntax::parse(&src).unwrap_or_else(|d| panic!("{}", d.render("bench", &src)));
    let elapsed = start.elapsed();
    println!(
        "bench: parsed {lines} lines ({} declarations) in {elapsed:.2?}",
        file.items.len()
    );
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

/// One block of varied, valid code; `{i}` makes the names unique.
const BLOCK: &str = r#"struct Punkt{i} {
    var x: Float
    var y: Float
    fn avstand(til: Punkt{i}) -> Float {
        let dx = x - til.x
        let dy = y - til.y
        (dx * dx + dy * dy).sqrt()
    }
    mut fn flytt(dx: Float) {
        x += dx
    }
}
enum Form{i} {
    sirkel(radius: Float)
    rektangel(b: Float, h: Float)
    punkt
}
fn areal{i}(f: Form{i}) -> Float {
    match f {
        .sirkel(r) => 3.14 * r * r
        .rektangel(b, h) => b * h
        .punkt => 0.0
    }
}
fn sum{i}(tall: [Int]) -> Int {
    var s = 0
    for t in tall {
        if t > 0 { s += t } else { s -= 1 }
    }
    tall.filter { x in x % 2 == 0 }.map { x in x * 2 }.fold(s) { a, b in a + b }
}
fn tekst{i}(navn: String?, n: Int) -> String {
    guard let v = navn else { return "ingen" }
    "\(v): \(n)"
}
async fn hent{i}(d: Dir) throws -> String {
    let f = try await d.åpne("a{i}.txt")
    try await f.lesAlt()
}
"#;

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn check_100k_lines() {
    let block_lines = BLOCK.lines().count();
    let mut src = String::new();
    let mut i = 0;
    while src.lines().count() + block_lines <= 100_000 {
        src.push_str(&BLOCK.replace("{i}", &i.to_string()));
        i += 1;
    }
    while src.lines().count() < 100_000 {
        src.push_str("// fyll\n");
    }
    let lines = src.lines().count();
    let start = Instant::now();
    let result = varde_cli::check(&src);
    let elapsed = start.elapsed();
    if let Err(e) = &result {
        panic!(
            "benchmark program has errors: {}",
            e[0].render("bench", &src)
        );
    }
    println!("bench: type-checked {lines} lines ({i} blocks) in {elapsed:.2?}");
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

/// V4: the whole chain (check, lower, optimise, encode) on 100 000 lines
/// of varied code that `main` really uses; the module must also run.
#[test]
#[ignore = "benchmark, run with `just bench`"]
fn compile_100k_lines_of_varied_code() {
    let block_lines = BLOCK.lines().count() + 4;
    let mut decls = String::new();
    let mut main = String::from("fn main() {\n");
    let mut i = 0;
    while decls.lines().count() + main.lines().count() + block_lines < 100_000 {
        decls.push_str(&BLOCK.replace("{i}", &i.to_string()));
        writeln!(main, "    var p{i} = Punkt{i}(x: 1.0, y: 2.0)").unwrap();
        writeln!(main, "    p{i}.flytt(dx: 3.0)").unwrap();
        writeln!(
            main,
            "    print(tekst{i}(navn: \"n\", n: sum{i}(tall: [1, 2, 3])))"
        )
        .unwrap();
        writeln!(
            main,
            "    print(\"\\(areal{i}(f: .rektangel(b: 2.0, h: 3.0)) + p{i}.avstand(til: p{i}))\")"
        )
        .unwrap();
        i += 1;
    }
    main.push_str("}\n");
    let src = decls + &main;
    let lines = src.lines().count();
    assert!(lines >= 99_000, "{lines}");
    let start = Instant::now();
    let wasm =
        varde_cli::compile(&src).unwrap_or_else(|e| panic!("{}", e[0].render("bench", &src)));
    let elapsed = start.elapsed();
    println!(
        "bench: compiled {lines} lines ({i} blocks) to {} bytes in {elapsed:.2?}",
        wasm.len()
    );
    let out = varde_host_mock::run(&wasm).expect("the module runs");
    // sum: 1 + 2 + 3 = 6 from the loop, then fold adds 2 * 2 = 4: "n: 10".
    // areal 6.0 plus a distance of 0.0.
    assert_eq!(out.log.lines().count(), 2 * i);
    assert!(out.log.starts_with("n: 10\n6.0\n"), "{}", &out.log[..20]);
    assert_eq!(out.live, Some(0));
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

/// V5: the host boundary. Ignored by default; `just bench` runs it.
#[test]
#[ignore = "benchmark, run with `just bench`"]
fn ui_redraws_and_service_messages() {
    use std::path::Path;
    use varde_host_mock::host::{App, Handle, Restart, World};

    let teller = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/01_teller.varde"),
    )
    .unwrap();
    let wasm = varde_cli::compile(&teller).unwrap();
    let mut app = App::load(&wasm, true, &[]).unwrap();
    app.start().unwrap();
    let n = 5_000;
    let start = Instant::now();
    for _ in 0..n {
        app.press("Øk").unwrap();
    }
    let elapsed = start.elapsed();
    println!(
        "bench: {n} UI presses (a full redraw each) in {elapsed:.2?}, {:.0}/s",
        n as f64 / elapsed.as_secs_f64()
    );

    // A message to a service and the reply back: the whole host boundary.
    let src = "tjeneste Ekko {
    melding ekko(n: Int) -> Int { n + 1 }
}

app K {
    uses ekko: Ekko
    @tilstand var n = 0
    vis { Kolonne { Tekst(\"\\(n)\")
        Knapp(\"Kjør\") { await kjør() } } }
    async fn kjør() {
        do { n = try await ekko.ekko(n) } catch { n = -1 }
    }
}
";
    let world = World::new();
    let service = varde_cli::compile_unit(src, Some("Ekko")).unwrap();
    world
        .add_service("Ekko", &service, &[], Restart::Never)
        .unwrap();
    let client = varde_cli::compile_unit(src, Some("K")).unwrap();
    let mut app = App::load_in(&world, &client, true, &[Handle::Gate("Ekko".into())]).unwrap();
    app.start().unwrap();
    // The mock gives each instance a fixed fuel budget; a message costs
    // far more of it than a press, so this part runs fewer rounds.
    let m = 1_000;
    let start = Instant::now();
    for _ in 0..m {
        app.press("Kjør").unwrap();
        app.settle().unwrap();
    }
    let elapsed = start.elapsed();
    assert!(app.tree().contains("Tekst \"1000\""), "{}", app.tree());
    println!(
        "bench: {m} service messages (encode, gate, reply, redraw) in {elapsed:.2?}, {:.0}/s",
        m as f64 / elapsed.as_secs_f64()
    );
}

/// The engine benchmark of V6 task 12: our interpreter against `wasmi` on
/// every run test, with the same work on both sides (decode, validate,
/// instantiate, run).
#[test]
#[ignore = "benchmark, run with `just bench`"]
fn engine_against_wasmi() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut modules = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("tests/run") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let src = std::fs::read_to_string(&path).expect("source");
        modules.push((name, varde_cli::compile(&src).expect("compiles")));
    }
    assert!(modules.len() >= 40);

    // Both engines must give the same answer before their speed matters.
    for (name, wasm) in &modules {
        let ours = varde_host_mock::run(wasm).unwrap_or_else(|e| panic!("{name}: {e}"));
        let theirs = run_wasmi(wasm).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(ours.log, theirs.0, "{name}: different log");
        assert_eq!(ours.live, theirs.1, "{name}: different live count");
    }

    let rounds = 3;
    let start = Instant::now();
    for _ in 0..rounds {
        for (_, wasm) in &modules {
            varde_host_mock::run(wasm).expect("runs");
        }
    }
    let ours = start.elapsed();
    let start = Instant::now();
    for _ in 0..rounds {
        for (_, wasm) in &modules {
            run_wasmi(wasm).expect("runs");
        }
    }
    let theirs = start.elapsed();
    let ratio = ours.as_secs_f64() / theirs.as_secs_f64();
    println!(
        "bench: varde-wasm {ours:.2?} vs wasmi {theirs:.2?} for {} programs x{rounds} ({ratio:.2}x)",
        modules.len()
    );
    assert!(
        ratio < 50.0,
        "the interpreter is unreasonably slow: {ratio:.2}x wasmi"
    );
}

/// `wasmi` running `main` with just `log_write`, the reference side.
fn run_wasmi(wasm: &[u8]) -> Result<(String, Option<i32>), String> {
    use wasmi::{Caller, Config, Engine, Linker, Module, Store};

    #[derive(Default)]
    struct Out {
        log: String,
    }

    fn log_write(
        mut c: Caller<'_, Out>,
        handle: i32,
        ptr: i32,
        len: i32,
    ) -> Result<(), wasmi::Error> {
        if handle != varde_rt::LOG_HANDLE {
            return Err(wasmi::Error::new("bad log handle"));
        }
        let mem = c
            .get_export(varde_rt::MEMORY)
            .and_then(|e| e.into_memory())
            .ok_or_else(|| wasmi::Error::new("no memory"))?;
        let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
        let end = ptr
            .checked_add(len)
            .filter(|e| *e <= mem.data(&c).len())
            .ok_or_else(|| wasmi::Error::new("outside memory"))?;
        let bytes = mem.data(&c)[ptr..end].to_vec();
        let text = String::from_utf8(bytes).map_err(|_| wasmi::Error::new("not UTF-8"))?;
        let log = &mut c.data_mut().log;
        log.push_str(&text);
        log.push('\n');
        Ok(())
    }

    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, wasm).map_err(|e| e.to_string())?;
    let mut store = Store::new(&engine, Out::default());
    store
        .set_fuel(varde_host_mock::FUEL)
        .map_err(|e| e.to_string())?;
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(varde_rt::HOST_MODULE, varde_rt::LOG_WRITE, log_write)
        .map_err(|e| e.to_string())?;
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .map_err(|e| e.to_string())?;
    let f = instance
        .get_typed_func::<(), ()>(&store, varde_rt::ENTRY)
        .map_err(|e| e.to_string())?;
    f.call(&mut store, ()).map_err(|e| e.to_string())?;
    let live = instance
        .get_typed_func::<(), i32>(&store, varde_rt::LIVE_EXPORT)
        .ok()
        .and_then(|f| f.call(&mut store, ()).ok());
    Ok((store.into_data().log, live))
}
