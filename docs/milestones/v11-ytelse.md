**Status: lukket 14. des 2026. Ekstern vurdering (meldt av Oliver): bestått, karakter 5, med lekse til senere (se «Restliste» under). Tidligere gradert av fersk underagent: runde 1 og 2 begge 4/4/3/4/4. Startet etter V10 (Olivers ønske 13. des 2026: «få alt i toppstand, performance nær så bra som Rust»).** Tall og forklaring: `docs/reports/perf-baseline.md` og `docs/reports/full-benchmark.md`; beslutningene D142–D154.<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# V11-ytelse – Varde-programmer så raske som Rust

**Status: pågår. P0 og P1 gjort, P2 og P3 delvis (14. des 2026), P4 gradert første gang (overall 4; målet er ikke nådd, så milepælen er åpen). Startet etter V10 (Olivers ønske 13. des 2026: «få alt i toppstand, performance nær så bra som Rust»).** Tall og forklaring: `docs/reports/perf-baseline.md`; beslutning D142.

## 1. Mål og utgangspunkt
Målet er at maskinkoden `varde-aot` lager fra Varde-programmer er nær Rust (`-O`) på vanlige benchmark-programmer, på x86-64 og ARM64. Kravet fra V7 er 2x. Målt (ARM64, `docs/reports/aot-slow-path.md`): hash ca. 1,26x, memory 1,30x, recursion 1,33x. Det er bare tre små programmer. **Ingen har målt noe på x86-64**, og ingen større programmer er målt.

Skyen er x86-64, og testverten kan kjøre AOT-koden nativt der (`native_x86.rs`, 8 tester). Det betyr at x86-64 kan måles her. ARM64 kan ikke det.

Benchmark-sakene Oliver sendte (tall fra en ukjent kilde, brukt bare til å velge programmer, ikke som fasit): primtall, Fibonacci, Mandelbrot, binary trees, k-nucleotide, tekstbehandling, dispatch. Fra Computer Language Benchmarks Game: binary-trees, fannkuch-redux, fasta, k-nucleotide, mandelbrot, n-body, pi-digits, regex-redux, reverse-complement, spectral-norm.

## 2. Regler
- Måling før endring, og etter. Alle tall som forholdstall mot Rust `-O` på samme maskin, minste av mange kjøringer, med spredning (som i `aot-slow-path.md`).
- Rust-programmet gjør det samme (samme algoritme, samme data), skrevet for hånd i repoet.
- Resultatene må være like (samme utdata) før tiden telles.
- **Ikke endre IR-optimereren i Rust uten å gjøre det likt i Varde-kompilatoren** (`compiler/*.varde`): modulene skal være byte for byte like (V10). Foretrekk forbedringer i `varde-aot` (WASM → maskinkode), som ikke påvirker modulene.
- Ingen test svekkes. `bench::aot_against_rust` er en gate; den skal ikke svekkes.

## 3. Delsteg
- [x] **P0 Målerigg og korpus** (10 Varde-programmer med Rust-motstykke og 5 WAT-kjerner; `just perf`; rapport skrevet; korpuset skal utvides til 10–15). Ti–femten benchmark-programmer i Varde (`bench/`) med like Rust-programmer, en driver som kompilerer, kjører nativt (x86-64 her), sjekker lik utdata, og skriver forholdstall. Akseptanse: `just perf` skriver en tabell; første tall for x86-64 ligger i `docs/reports/perf-baseline.md`.
- [x] **P1 Finn hvor tiden går** (gjort per program med `PERF_DUMP_DIR`; årsakene står i rapporten §3–4). For de tre dårligste programmene: sammenlign IR, WASM og maskinkode mot Rusts. Akseptanse: en rangert liste over årsaker med målt effekt.
- [ ] **P2 Rettelser i `varde-aot`** (gjort: se rapporten §3; gjenstår: typebasert alias-analyse, løftet enhetlig-sjekk, mer coalescing, deling med konstant via magiske tall) (registertildeling, kallkonvensjon på x86-64 som i D66, konstanter, peephole), én om gangen, hver med før/etter-tall og fuzz mot tolken. Akseptanse: forholdstallene går ned, ingen regresjon, fuzz og spesifikasjonskorpus grønt.
- [ ] **P3 Rettelser i runtime (`rt`)** (allokator, strenger, lister) der P1 peker dit. Endringen gjøres likt i Rust og Varde (D139-mønsteret). **Delvis:** `rt_str_append` (D143) gjort, `strings` 340× → 1,6×, bootstrap stage2 = stage3 (963 858 byte). Ordbok med hash-indeks gjort (D145, `dict` 650× → 4,9×). D148 (ordbok uten boks), D151 (kompakte `Bool`-tabeller, speilet i `compiler/*.varde`; bootstrap 977 496 byte) gjort. Gjenstår: `[UInt8]` kompakt, og løfting av eierskapssjekk ut av løkker (`primes` 2,8×).
- [ ] **P4 Mål og rapport.** Tabell mot Rust for hele korpuset, på x86-64; ARM64 føres som ikke kjørt med kommandoer til Oliver. Fersk underagent setter karakterer. (Ekstern vurderer ga bestått/5 på `full-benchmark.md`, meldt av Oliver; lekse: gjenstående punkter i rapporten §8.)
- Mål: alle programmer innen 1,5x av Rust, de fleste innen 1,25x. Settes opp på nytt etter P1 når vi vet hva som er mulig.

## 4. Ikke i denne planen
Raskere kompilator (`varde build` går fortsatt på Rust; Varde-kompilatoren er ca. 240x tregere), og alt som ikke er kjøretidsfart.

## Restliste (lekse til senere, ikke del av V11)
- `primes`: eierskaps- og grensesjekk per tilordning i sil-løkka (ca. 32 instruksjoner per iterasjon; løfte sjekk og lengdelast ut av løkka krever løkkerotasjon og at den langsomme veien (kopi-ved-skriving) flyttes ut av løkka).
- **Måling før LICM (15. des 2026, x86-64, `PERF_DUMP_DIR`, `spectral`):** den indre løkka i `multA` er 9–12 blokker per iterasjon, nesten alle overflytsjekker i `a(i:j:)` (`add`/`mul` med `Num(240)`-grenser) og én grensesjekk mot lengden. Det eneste som er løkke-invariant er lengdelasten (`Load` ved offset 16 av `v`) og konverteringen av den, altså 2–3 av ca. 45 instruksjoner (ca. 5–7 %). Resten er sjekker Varde har ved definisjon (heltall trapper ved overflyt); mot Rust med samme sjekker er forholdet 1,2–1,6 (`full-benchmark.md`). LICM av lengdelasten krever aliasanalyse mot `Call(15)` i den kalde banen og lagringer til samme tabell. Ikke gjort: forventet gevinst er liten mot risikoen i en ny løkkeanalyse som måtte bevises mot hele AOT-korpuset. Gjøres bare hvis Oliver ber om det.
- `nbody`, `spectral`: løkke-invariante lastinger og typebasert aliasanalyse (som skiller felt fra tabellelementer).
- AOT koblet inn i CLI-en med typet lowering (i dag brukes typet minne bare i perf-riggen og Varde-modulene).
- ARM64-tidsmåling av de ti Varde-programmene (perf-riggen er bare x86-64).
