// SPDX-License-Identifier: Apache-2.0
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
        match varde_cli::compile(&src) {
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
                    assert!(e.starts_with("trap"), "iteration {i}: {e}\nsource: {src:?}");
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
