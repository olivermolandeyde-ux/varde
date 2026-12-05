// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Deterministic fuzzing of the whole front end (see docs/decisions.md D2).
//! Properties: the compiler never panics, and whatever it accepts is a valid
//! module that the host can instantiate. `VARDE_FUZZ_ITERS` sets the count.

/// xorshift64*: small, seedable, good enough to drive a fuzzer.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const FRAGMENTS: &[&str] = &[
    "fn",
    "main",
    "print",
    "blåbær",
    "(",
    ")",
    "{",
    "}",
    ",",
    "\"",
    "\"hei\"",
    "\\",
    "\\n",
    "//",
    "\n",
    " ",
    "_",
    "x1",
    "🙂",
    "\"æ\\t\"",
    "fn main() {",
    "print(\"a\")",
    "\0",
    "\u{feff}",
    "/",
    "let",
    "var",
    "if",
    "else",
    "match",
    "=>",
    "->",
    "..<",
    "...",
    "?",
    "??",
    "?.",
    "!",
    ".",
    ":",
    ";",
    "[",
    "]",
    "<",
    ">",
    "=",
    "+=",
    "&&",
    "|",
    "@tilstand",
    "app",
    "vis",
    "tjeneste",
    "melding",
    "uses",
    "restart",
    "struct",
    "enum",
    "protocol",
    "extend",
    "const",
    "async",
    "await",
    "try",
    "throws",
    "catch",
    "do",
    "guard",
    "defer",
    "for",
    "in",
    "while",
    "return",
    "is",
    "as",
    "nil",
    "self",
    "1",
    "0x",
    "1.5",
    "1e",
    "\"\\(",
    "\\(a)\"",
    "/*",
    "*/",
    "#språk norsk\n",
    "hvis",
    "Int",
    "{ x in",
    "(a: Int)",
    "comptime",
    "weak",
    "pub",
    "import a.b",
    "-",
    "*",
    "~",
    "\\u{",
    "é",
    "\t",
    " .25",
    "3 .",
    ".hvis",
    "la",
    "sann",
    "\"\\(hvis a { 1 } ellers { 2 })\"",
    "a.vent",
];

fn input(rng: &mut Rng, seeds: &[String]) -> String {
    match rng.below(4) {
        // Long or deep: one or two fragments repeated many times.
        3 => {
            let a = FRAGMENTS[rng.below(FRAGMENTS.len())];
            let b = FRAGMENTS[rng.below(FRAGMENTS.len())];
            let body = format!("{a}{b}").repeat(1 << rng.below(13));
            format!("fn main() {{\n x = a{body}{} }}", b.repeat(rng.below(3)))
        }
        // Raw bytes, made valid UTF-8 the way a file reader would.
        0 => {
            let bytes: Vec<u8> = (0..rng.below(64)).map(|_| rng.next() as u8).collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        // Token soup: structurally plausible, mostly wrong.
        1 => (0..rng.below(40))
            .map(|_| FRAGMENTS[rng.below(FRAGMENTS.len())])
            .collect(),
        // A valid program with a few characters removed, repeated or replaced.
        _ => {
            let mut chars: Vec<char> = seeds[rng.below(seeds.len())].chars().collect();
            for _ in 0..=rng.below(4) {
                let at = rng.below(chars.len());
                match rng.below(3) {
                    0 => drop(chars.remove(at)),
                    1 => chars.insert(at, chars[at]),
                    _ => {
                        let piece = FRAGMENTS[rng.below(FRAGMENTS.len())];
                        chars.splice(at..=at, piece.chars());
                    }
                }
                if chars.is_empty() {
                    break;
                }
            }
            chars.into_iter().collect()
        }
    }
}

#[test]
fn parser_never_panics() {
    let iters: u64 = std::env::var("VARDE_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let seeds: Vec<String> = ["tests/run", "examples"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert!(seeds.len() >= 24, "seed corpus is missing files");
    let mut rng = Rng(0x5eed_0f7a_2de5);
    let (mut accepted, mut rejected, mut parsed) = (0u64, 0u64, 0u64);
    for i in 0..iters {
        let src = input(&mut rng, &seeds);
        let _ = varde_syntax::lex(&src);
        // Recovery must finish, stay within the error limit, and agree with
        // the first-error parser about the first error.
        let (_, all) = varde_syntax::parse_all(&src);
        assert!(all.len() <= 51, "{src:?}");
        for d in &all {
            assert!(
                d.span.start <= d.span.end && d.span.end <= src.len(),
                "{src:?}"
            );
            assert!(src.is_char_boundary(d.span.start) && src.is_char_boundary(d.span.end));
            assert!(
                varde_syntax::messages::lookup(&d.message).complete,
                "{:?}",
                d.message
            );
            if let Some(fix) = &d.suggestion {
                let (start, end) = (fix.span.start, fix.span.end);
                assert!(start <= end && end <= src.len(), "{src:?}");
                assert!(
                    src.is_char_boundary(start) && src.is_char_boundary(end),
                    "{src:?}"
                );
                let _ = fix.apply(&src);
            }
        }
        assert_eq!(
            all.first(),
            varde_syntax::parse(&src).err().as_ref(),
            "{src:?}"
        );
        match varde_syntax::parse(&src) {
            Ok(_) => parsed += 1,
            Err(d) => {
                let (start, end) = (d.span.start, d.span.end);
                assert!(start <= end && end <= src.len(), "{src:?}");
                // Later stages slice the source by span.
                assert!(
                    src.is_char_boundary(start) && src.is_char_boundary(end),
                    "{src:?}"
                );
                // Every message the parser can produce has a code and a translation.
                let entry = varde_syntax::messages::lookup(&d.message);
                assert!(entry.complete, "missing in catalogue: {:?}", d.message);
                let _ = d.report("fuzz", &src, varde_syntax::Lang::Norwegian);
            }
        }
        let started = std::time::Instant::now();
        let compiled = varde_cli::compile(&src);
        if std::env::var("VARDE_FUZZ_SLOW").is_ok() && started.elapsed().as_millis() > 20 {
            println!("SLOW {:?} {:?}", started.elapsed(), src);
        }
        match compiled {
            Err(errors) => {
                rejected += 1;
                for d in &errors {
                    let entry = varde_syntax::messages::lookup(&d.message);
                    assert!(entry.complete, "missing in catalogue: {:?}", d.message);
                    // Rendering must cope with any span the compiler produced.
                    assert!(
                        d.span.start <= d.span.end && d.span.end <= src.len(),
                        "{src:?}"
                    );
                    let _ = d.render("fuzz", &src);
                }
            }
            Ok(wasm) => {
                accepted += 1;
                if let Err(e) = varde_host_mock::run(&wasm) {
                    assert!(
                        e.starts_with("trap") || e.starts_with("no 'main' export"),
                        "iteration {i}: {e}\nsource: {src:?}"
                    );
                }
            }
        }
    }
    println!("fuzz: {iters} inputs, {parsed} parsed, {accepted} compiled, {rejected} rejected");
    assert!(
        accepted > 0 && rejected > 0,
        "fuzzer must reach both outcomes"
    );
}

#[test]
fn vapi_parser_never_panics() {
    let iters: u64 = std::env::var("VARDE_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api");
    let seeds: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    let mut rng = Rng(0x0a91_5eed_1234_5678);
    let (mut accepted, mut rejected) = (0u64, 0u64);
    for _ in 0..iters {
        let src = input(&mut rng, &seeds);
        match varde_syntax::vapi::parse_vapi(&src) {
            Ok(api) => {
                accepted += 1;
                // The handle rule must hold for everything the parser accepts.
                for f in &api.fns {
                    let first = f.params.first().map(|p| &p.1);
                    assert!(
                        matches!(first, Some(varde_syntax::vapi::ApiType::Handle(_))),
                        "{src:?}"
                    );
                }
            }
            Err(d) => {
                rejected += 1;
                assert!(
                    d.span.start <= d.span.end && d.span.end <= src.len(),
                    "{src:?}"
                );
                let entry = varde_syntax::messages::lookup(&d.message);
                assert!(entry.complete, "missing in catalogue: {:?}", d.message);
            }
        }
    }
    println!("fuzz vapi: {iters} inputs, {accepted} accepted, {rejected} rejected");
    assert!(
        accepted > 0 && rejected > 0,
        "fuzzer must reach both outcomes"
    );
}

#[test]
fn fmt_is_idempotent() {
    use varde_syntax::fmt::{Keywords, format};
    let iters: u64 = std::env::var("VARDE_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let seeds: Vec<String> = ["tests/run", "examples"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    let mut rng = Rng(0x0f0f_1234_dead_beef);
    let mut formatted = 0u64;
    for _ in 0..iters {
        let src = input(&mut rng, &seeds);
        if varde_syntax::parse(&src).is_err() {
            continue;
        }
        // Anything that parses must format; an error here is the safety
        // net catching a formatter bug.
        let out = format(&src, Keywords::Keep).unwrap_or_else(|e| panic!("{e:?}\nsource: {src:?}"));
        let again = format(&out, Keywords::Keep).unwrap();
        assert_eq!(again, out, "not idempotent\nsource: {src:?}");
        let norsk = match format(&src, Keywords::Norwegian) {
            Ok(text) => Some(text),
            // Refusing because a name would become a keyword is correct;
            // anything else (such as the safety net) is a formatter bug.
            Err(e)
                if e.iter()
                    .all(|d| d.message.contains("is a keyword in Norwegian mode")) =>
            {
                None
            }
            Err(e) => panic!("{e:?}\nsource: {src:?}"),
        };
        if let Some(norsk) = norsk {
            let english =
                format(&norsk, Keywords::English).unwrap_or_else(|e| panic!("{e:?}\n{norsk:?}"));
            assert_eq!(
                format(&english, Keywords::Norwegian).unwrap(),
                norsk,
                "{src:?}"
            );
        }
        formatted += 1;
    }
    println!("fuzz fmt: {iters} inputs, {formatted} formatted");
    assert!(formatted > 0);
}

/// Programs that parse but are wrong in every way: the examples with words
/// swapped, removed or repeated. The checker must never panic, and every
/// error must have a valid position and a catalogue entry.
#[test]
fn checker_never_panics() {
    let iters: u64 = std::env::var("VARDE_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let seeds: Vec<String> = ["examples", "tests/run", "tests/check/ok"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    // Every token text in the seeds, to swap in.
    let mut words: Vec<String> = Vec::new();
    let mut spans: Vec<Vec<(usize, usize)>> = Vec::new();
    for s in &seeds {
        let tokens = varde_syntax::lex(s).map(|l| l.tokens).unwrap_or_default();
        let list: Vec<(usize, usize)> = tokens
            .iter()
            .filter(|t| t.kind != varde_syntax::TokenKind::Eof)
            .map(|t| (t.span.start, t.span.end))
            .collect();
        words.extend(list.iter().map(|(a, b)| s[*a..*b].to_string()));
        spans.push(list);
    }
    words.sort();
    words.dedup();
    let mut rng = Rng(0x0c4e_c4e7_0000_0001);
    let (mut checked, mut with_errors) = (0u64, 0u64);
    for i in 0..iters {
        let k = rng.below(seeds.len());
        let (seed, list) = (&seeds[k], &spans[k]);
        if list.is_empty() {
            continue;
        }
        let mut src = seed.clone();
        // Apply edits from the back so earlier spans stay valid.
        let mut picks: Vec<usize> = (0..=rng.below(3)).map(|_| rng.below(list.len())).collect();
        picks.sort_unstable();
        picks.dedup();
        for &p in picks.iter().rev() {
            let (a, b) = list[p];
            let replacement = match rng.below(3) {
                0 => words[rng.below(words.len())].clone(),
                1 => String::new(),
                _ => format!("{} {}", &seed[a..b], &seed[a..b]),
            };
            src.replace_range(a..b, &replacement);
        }
        if varde_syntax::parse(&src).is_err() {
            continue;
        }
        checked += 1;
        // A stack overflow aborts without a message; with this set, the
        // file holds the input that did it.
        if let Ok(path) = std::env::var("VARDE_FUZZ_TRACE") {
            std::fs::write(path, &src).unwrap();
        }
        if let Err(errors) = varde_cli::check(&src) {
            with_errors += 1;
            for d in &errors {
                let (start, end) = (d.span.start, d.span.end);
                assert!(
                    start <= end && end <= src.len(),
                    "iteration {i}: {d:?}\nsource: {src:?}"
                );
                assert!(
                    src.is_char_boundary(start) && src.is_char_boundary(end),
                    "{src:?}"
                );
                assert!(
                    varde_syntax::messages::lookup(&d.message).complete,
                    "not in the catalogue: {:?}\nsource: {src:?}",
                    d.message
                );
                if let Some(fix) = &d.suggestion {
                    assert!(fix.span.end <= src.len() && src.is_char_boundary(fix.span.start));
                }
                let _ = d.report("fuzz", &src, varde_syntax::Lang::Norwegian);
            }
        }
    }
    println!(
        "fuzz checker: {iters} mutations, {checked} parsed and checked, {with_errors} with type errors"
    );
    assert!(checked > 0 && with_errors > 0);
}

/// Valid programs, mutated token by token, compiled with and without the
/// optimiser: code generation must never panic or produce a module the
/// host rejects, and both builds must do the same (same log, or both
/// trap or run out of budget).
#[test]
fn codegen_never_panics() {
    let iters: u64 = std::env::var("VARDE_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map_or(400, |n| n / 10);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let seeds: Vec<String> = ["examples", "tests/run"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    type Kind = std::mem::Discriminant<varde_syntax::TokenKind>;
    let mut by_kind: std::collections::HashMap<Kind, Vec<String>> = Default::default();
    let spans: Vec<Vec<(usize, usize, Kind)>> = seeds
        .iter()
        .map(|s| {
            let list: Vec<(usize, usize, Kind)> = varde_syntax::lex(s)
                .map(|l| l.tokens)
                .unwrap_or_default()
                .iter()
                .filter(|t| t.kind != varde_syntax::TokenKind::Eof)
                .map(|t| (t.span.start, t.span.end, std::mem::discriminant(&t.kind)))
                .collect();
            for (a, b, k) in &list {
                by_kind.entry(*k).or_default().push(s[*a..*b].to_string());
            }
            list
        })
        .collect();
    let mut words: Vec<String> = seeds
        .iter()
        .zip(&spans)
        .flat_map(|(s, l)| l.iter().map(|(a, b, _)| s[*a..*b].to_string()))
        .collect();
    words.sort();
    words.dedup();
    let mut rng = Rng(0xc0de_6e4e_0000_0002);
    let (mut compiled, mut ran) = (0u64, 0u64);
    for i in 0..iters {
        let k = rng.below(seeds.len());
        let (seed, list) = (&seeds[k], &spans[k]);
        if list.is_empty() {
            continue;
        }
        let mut src = seed.clone();
        let (a, b, kind) = list[rng.below(list.len())];
        let replacement = match rng.below(6) {
            // Mostly a token of the same kind: names for names, numbers for
            // numbers, so more mutants still type-check.
            0..=2 => {
                let same = &by_kind[&kind];
                same[rng.below(same.len())].clone()
            }
            3 => words[rng.below(words.len())].clone(),
            4 => String::new(),
            _ => format!("{} {}", &seed[a..b], &seed[a..b]),
        };
        src.replace_range(a..b, &replacement);
        // A stack overflow aborts without a message: keep the input first.
        if let Ok(path) = std::env::var("VARDE_FUZZ_TRACE") {
            std::fs::write(path, &src).unwrap();
        }
        if varde_cli::check(&src).is_err() {
            continue;
        }
        let (Ok(plain), Ok(opt)) = (
            varde_cli::compile_module(&src, false),
            varde_cli::compile_module(&src, true),
        ) else {
            continue;
        };
        compiled += 1;
        let run = |m: &varde_ir::ir::Module| {
            match varde_host_mock::run_with_fuel(&varde_wasmgen::emit(m), 2_000_000) {
                Ok(o) => {
                    // A program that ends normally must have freed everything.
                    // (Except when the mutant lost a `weak`: a strong cycle
                    // is never freed, as the spec says.)
                    let cycle_possible = src.matches("weak").count() < seed.matches("weak").count();
                    if !cycle_possible {
                        assert_eq!(o.live, Some(0), "iteration {i}: leak\nsource: {src:?}");
                    }
                    Ok(o.log)
                }
                Err(e) => {
                    assert!(
                        !e.starts_with("invalid module"),
                        "iteration {i}: {e}\nsource: {src:?}"
                    );
                    // Traps and an empty budget are allowed; which one hit
                    // first can differ, since optimised code uses less fuel.
                    Err(())
                }
            }
        };
        let (x, y) = (run(&plain), run(&opt));
        if let (Ok(x), Ok(y)) = (&x, &y) {
            assert_eq!(
                x, y,
                "iteration {i}: optimised code differs\nsource: {src:?}"
            );
            ran += 1;
        }
    }
    println!("codegen fuzz: {iters} inputs, {compiled} compiled, {ran} ran to the end");
    assert!(iters < 100 || compiled > 0, "no mutated program compiled");
}

/// What the host says to a module is not trusted either: apps and services
/// get answers for operations that do not exist, wrong statuses, huge
/// values, events for callbacks that are not there, and requests that are
/// not valid messages. A module may trap (the host then starts it over),
/// but it must never take the host down, and a clean answer leaves no
/// operation in a half state (the next press still works).
#[test]
fn host_boundary_never_crashes_the_module() {
    use varde_host_mock::host::{App, Handle, Restart, World};
    let iters: u64 = std::env::var("VARDE_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map_or(300, |n| n / 100);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |n: &str| std::fs::read_to_string(root.join("examples").join(n)).unwrap();
    let async_src = format!(
        "{}app Test {{\n    uses nett: Net\n    uses klokke: Clock\n    @tilstand var t = \"\"\n    vis {{ Kolonne {{ Tekst(t)\n        Knapp(\"Alle\") {{ await alle() }}\n        Knapp(\"Frist\") {{ await frist() }} }} }}\n    async fn alle() {{ let r = await hentAlle(nett, [\"https://a.example/1\"])\n        t = \"\\(r.antall)\" }}\n    async fn frist() {{ t = await medFrist(klokke, nett) }}\n}}\n",
        read("14_async.varde")
    );
    let service_src = read("16_tjeneste.varde");
    let mut cases: Vec<(Vec<u8>, Vec<Handle>)> = Vec::new();
    for (src, unit, uses) in [
        (read("01_teller.varde"), "Teller", vec![]),
        (read("17_komponenter.varde"), "Gjøremål", vec![]),
        (
            read("13_capabilities.varde"),
            "Notater",
            vec![Handle::Files, Handle::Clock],
        ),
        (async_src, "Test", vec![Handle::Net, Handle::Clock]),
    ] {
        let wasm =
            varde_cli::compile_unit(&src, Some(unit)).unwrap_or_else(|e| panic!("{unit}: {e:?}"));
        cases.push((wasm, uses));
    }
    let mut rng = Rng(0x4057_b0d4_0000_0003);
    let wild = |rng: &mut Rng| -> i64 {
        match rng.below(6) {
            0 => 0,
            1 => -1,
            2 => i64::MAX,
            3 => i64::MIN,
            4 => (rng.next() % 40) as i64,
            _ => rng.next() as i64,
        }
    };
    let mut traps = 0u64;
    for i in 0..iters {
        let (wasm, uses) = &cases[i as usize % cases.len()];
        let mut app = App::load(wasm, true, uses).expect("loads");
        app.start().expect("starts");
        for _ in 0..12 {
            let r = match rng.below(5) {
                0 => app.answer(
                    wild(&mut rng) as i32,
                    (rng.next() % 12) as i32,
                    wild(&mut rng),
                ),
                1 => app.event_raw(
                    wild(&mut rng) as i32,
                    wild(&mut rng) as i32,
                    (rng.next() % 64) as i32,
                ),
                2 => app.event_raw((rng.next() % 48) as i32, 0, 0),
                3 => {
                    let titles = ["Øk", "Alle", "Frist", "Last", "Lagre", "Legg til"];
                    let _ = app.press(titles[rng.below(titles.len())]);
                    app.settle()
                }
                _ => app.advance((rng.next() % 1000) as i64),
            };
            if let Err(e) = r {
                assert!(
                    e.starts_with("trap:") || e.starts_with("no ") || e.contains("no handler"),
                    "the host failed, not the module: {e}"
                );
                if e.starts_with("trap:") {
                    traps += 1;
                    break;
                }
            }
        }
    }
    // Services: the bytes of a request are whatever the host makes of them.
    let service = varde_cli::compile_unit(&service_src, Some("Lager")).unwrap();
    for _ in 0..iters {
        let world = World::new();
        world
            .add_service(
                "Lager",
                &service,
                &[],
                Restart::Always {
                    max: 1_000_000,
                    per_ms: 1,
                },
            )
            .expect("service starts");
        let mut app = App::load_in(&world, &service, false, &[]).expect("loads");
        for _ in 0..6 {
            let n = rng.below(40);
            let bytes: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
            if let Err(e) = app.deliver_request(wild(&mut rng) as i32, &bytes) {
                assert!(e.starts_with("trap:") || e.starts_with("no "), "{e}");
            }
        }
    }
    println!("host boundary fuzz: {iters} rounds, {traps} module traps");
}
