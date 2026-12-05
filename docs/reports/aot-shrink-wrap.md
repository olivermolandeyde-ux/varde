<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Rapport: AOT med caller-saved registre og shrink-wrapping (D80)

Designet står i `docs/analysis/aot-shrink-wrap.md`, beslutningen i D80. Alt under er målt på denne maskinen (Apple Silicon, ARM64 nativt). x86-64 er ikke målt (D41) og er uendret.

## 1. Årsak, etablert med evidens
D79 sa at `recursion` var bundet av lagring og henting av callee-saved registre i hvert kall, men det var en tolkning. Jeg testet den før jeg rørte registerfordeleren: et håndlagt frameless blad-prefiks (`lsl; cmp; b.ls; ret`) foran den genererte `tree`-koden ga **49,3 → 35,1 µs** (fem runder, beste av 30, samme resultat). Halvparten av de 32 765 kallene er blad, og de betalte full ramme: sju lagringer, sju hentinger og stakkgrensesjekk. Antall instruksjoner var ikke det som telte (D79 fjernet sju for 1 µs). Det som *ikke* er bevist er at mekanismen er store-to-load-forwarding; eksperimentet skiller den ikke fra «mer minnetrafikk per kall».

Etter første versjon av endringen viste målingen noe jeg ikke hadde regnet med: da bladstien var frameless ble *instruksjonsantall* viktig igjen. Første versjon ga 64 µs (verre enn før) fordi to-argument-kanten inn i den innrammede delen gikk via stakken (`sub sp`/`str`/`ldr`/`add sp` ×2). Parallell registerflytting, parametrene stående i `x0`–`x5`, kopier som alias i stedet for `mov`, og kortere stakkgrensesjekk (`cmp sp, x12`) tok den til 39 µs.

## 2. Arkitekturendringer
- `regalloc.rs`: `allocate_pools` med en flyktig pool (ARM64: `x6`, `x7`, `x8`, `x14`, `x15`). Et intervall får bare flyktig register hvis ingen kall ligger inni det. Med 0 flyktige registre (x86-64) er resultatet uendret.
- `lib.rs`: `Op::is_call()` (kall, indirekte kall, `memory.grow`).
- `shrink.rs` (ny): kopierer en ren entry-prefiks og en kort ren kjede som returnerer, foran funksjonen; `S` er blokken der rammen settes opp.
- `aarch64.rs`: frameless funksjoner (ingen kall, ingen callee-saved, ingen spill, ingen stakkargumenter), rammeoppsett i `S`, parallell registerflytting for flerargument-kanter, uavhengig stakkgrensesjekk i frameless kode, `cmp sp, x12`.
- `dce.rs`: `is_pure` delt med `shrink.rs`.
- Testdrivere (`jit.rs`, `run.rs`, `support/aarch64.rs`): trampolinene bevarer `x28`.

## 3. Filer
`crates/varde-aot/src/{aarch64,regalloc,lib,dce}.rs`, ny `shrink.rs`; tester `tests/{shrink,bench,jit,run}.rs` og `tests/support/aarch64.rs`; dokumenter `docs/decisions.md` (D80), `docs/STUBS.md`, `docs/analysis/aot-shrink-wrap.md`, denne rapporten.

## 4. Korrekthet
- En verdi som er live over et kall ligger aldri i et flyktig register. Regelen er konservativ (intervallet kan være lengre enn selve levetiden) og bevist mot et uavhengig livsløpsorakel i testen som kjører alle funksjoner i `tests/run` og `examples/` (over 500 funksjoner og over 500 kall).
- Delingen kopierer bare rene instruksjoner (ingen lagring, kall, felling eller global skriving), så å kjøre dem og så la originalen gjøre det samme på nytt kan ikke observeres. Etter allokering sjekkes at hele den frameless regionen fikk flyktige registre uten spill; ellers forkastes delingen.
- Stakkgrensesjekken er med i frameless kode, så en funksjon trapper likt uansett om rammen er fjernet. `sp` flyttes bare med multipler av 16 (strukturtest).
- Slow path: rammen settes opp før argumentene flyttes inn i de callee-saved registrene; feller i den innrammede delen går til den fulle epilogen, i den frameless delen til `ret`.

### Feil funnet av testene underveis
1. En blokk- eller funksjonsparameter er definert *før* blokkens første instruksjon. Var den første instruksjonen et kall, og parameteren ble brukt etterpå, ble den lagt i et flyktig register og ødelagt. Fanget av `tests/run/errors.varde` («objects still alive»). Rettet, og dekket av orakelet og av to mutasjonskontroller (å gjeninnføre den gamle regelen, og å fjerne kallsjekken helt, får testene til å feile: 2 og 7 tester).
2. Release-SIGBUS i `jit`-testene (undersøkt separat som bedt): trampolinene overskrev `x28`, som er callee-saved i plattform-ABI-en. Rust i release-modus har levende verdier der. Bevist: gammel trampoline krasjer (`signal: 10, SIGBUS`), ny passerer; alle `varde-aot`-tester er nå også grønne i `--release`. Ikke relatert til registerfordelingen.

## 5. Tester
Nye: `tests/shrink.rs` (11) og en uttømmende enhetstest av `parallel_move` (625 tilfeller). De dekker blad, ett kall, flere kall, betingede kall, rekursjon (fib, gcd, gjensidig rekursjon, `tree`), verdier over kall med 9 levende lokale og en kallet funksjon som trenger alle callee-saved registre, flere returveier, nøstede kall, registertrykk (20 levende verdier, spill), parametere på stakken, trap i slow path med retur i fast path, ukontrollert rekursjon som må gi stakktrap, og strukturtester (ingen ramme i blad, nøyaktig ett rammeoppsett, retur før rammen, `sp` i multipler av 16). Alle sammenligner mot tolken.

| Kommando | Resultat |
|---|---|
| `just check` | exit 0 |
| `just ci` (test, nostd, fuzz 300 000, bench, slow, selfhost) | exit 0, 4 min 43 s |
| `cargo test --release -p varde-aot` | grønn (var SIGBUS før) |

## 6. Måling (20 kjøringer per tilstand, samme metodikk som `e9b655e`)
| Kjerne | AOT før | AOT etter | Rust | Forhold før (median, min–maks) | Forhold etter (median, min–maks) |
|---|---|---|---|---|---|
| hash | 224,9 µs | 224,9 µs | 179,2 µs | 1,26 (1,25–1,26) | 1,26 (1,25–1,26) |
| memory | 617,7 µs | 617,5 µs | 474,7 µs | 1,30 (1,30–1,31) | 1,30 (1,30–1,30) |
| recursion | 49,3 µs | 39,0 µs | 26,6 µs | 1,86 (1,85–1,86), sd 0,004 | 1,47 (1,46–1,48), sd 0,008 |

Ytterligere 40 kjøringer av `recursion` etter endringen: median 1,47, min 1,46, maks **1,99**. Den ene kjøringen på 1,99 var Rusts raskeste modus (19,6 µs; vanlig 26,6, tidligere sett 22,6). Mot den er AOT-koden 39,0/19,6 = 1,99x: under 2x, men uten marginen. Så: målet er oppfylt i alle 60 kjøringer etter endringen, men marginen mot Rusts raskeste modus er 0,01. Jeg har ikke endret terskelen.

Statiske tall (`static_code_report` i `bench.rs`):

| Kjerne | ord før → etter | callee-saved-lagringer/hentinger før → etter | rammeoppsett før → etter | spill |
|---|---|---|---|---|
| hash | 47 → 29 | 9 → 0 | 1 → 0 | 0 → 0 |
| memory | 86 → 80 | 12 → 6 | 1 → 1 | 0 → 0 |
| recursion | 53 → 61 | 9 → 6 (bare på slow path) | 1 → 1 (ikke på blad-stien) | 0 → 0 |

`recursion` er 8 ord større: prefikset er kopiert foran. `hash` har ikke lenger noen ramme.

## 7. Gjenstående begrensninger
- Marginen mot Rusts raskeste modus (1,99x) er tynn. Ytterligere gevinst ligger i slow path (to stakkgrensesjekker, og entry-testen kjøres to ganger) og i rammeoppsettet (5 + 6 instruksjoner).
- Bare ARM64. x86-64 får ikke flyktige registre eller frameless funksjoner; det er ikke gjort fordi det ikke kan måles her (D41, D66).
- Shrink-wrapping er «tidlig utgang», ikke generell. Funksjoner der den tidlige utgangen ikke er en ren kjede som returnerer, får vanlig ramme.
- Gamle spill i store funksjoner er ikke undersøkt; spillrelaterte tall er null for kjernene og sjekket bare for `pressure`-testen (korrekthet, ikke ytelse).
- Kall med flere enn seks verdier avvises fortsatt av AOT (uendret).
