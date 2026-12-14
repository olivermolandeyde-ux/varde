<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Ytelse: Varde mot Rust på x86-64 (V11-ytelse, P0–P2)

**Status:** måling og to runder med forbedringer. Gradert av en fersk, uavhengig revisor (se §7). Milepælen er **ikke** ferdig: målet 1,5× mot vanlig Rust er nådd for 5–6 av 10 programmer (fib, mandelbrot, bintrees, dispatch, strings; dict og collatz ligger på grensen), ikke for primes, nbody og spectral.

## 1. Hvordan det måles
- Varde-siden er kompilert med `lower_x86_64_typed` (D146: Varde-moduler holder minnet typet); den vanlige `lower_x86_64` for vilkårlig WASM er litt tregere på nbody.
- Maskin: skyens x86-64 (4 kjerner), `--release`, kjørt nativt (`crates/varde-aot/tests/support/x86_native.rs`, `native_module.rs`).
- Hele Varde-programmer (`crates/varde-aot/tests/perf/*.varde`) kompileres av Varde-kompilatoren til WASM og så av `varde-aot` til maskinkode. Samme algoritme er skrevet for hånd i Rust (`tests/perf_varde.rs`, `-O`).
- Utdata sjekkes først: begge programmene må skrive samme linje. Så tas minste av fem kjøringer av hver.
- Kommando: `just perf` (kjører både `perf_x86` og `perf_varde`, ignorerte tester). `PERF_ONLY=<navn>` kjører ett program, `PERF_DUMP_DIR=<mappe>` skriver `.wasm`, `.ir` og `.bin` (maskinkode, se den med `objdump -D -b binary -m i386:x86-64 -M intel`).
- Spredningen mellom kjøringer er på denne delte maskinen opptil ±30 % og noen ganger toppet (nbody 24 ms og 49 ms med samme kode). Derfor er instruksjoner per kjøring (`just perf-count`, valgrind) det som regnes som mål på endringer; tidene under er beste av flere kjøringer.

## 2. Resultat (forholdstall Varde/Rust, lavere er bedre; beste av tre fulle kjøringer etter D153; spredning opptil ±30 %)
| Program | Første måling | Nå | Hva det er |
|---|---|---|---|
| fib (rekursjon, `Int`) | 5,5 | 1,5 (0,8–1,0 mot Rust med overflow-sjekk) | `fib(32)`; D153: ett nivå av rekursjonen rullet ut |
| collatz (heltall, deling, løkke) | 8,2 | 1,8 (1,05–1,1 mot Rust med overflow-sjekk) | lengste Collatz-kjede under 300 000 |
| primes (array av `Bool`) | 11,5 | 2,4 (1,7–2,2 mot Rust med overflow-sjekk) | sil til 2 000 000 |
| mandelbrot (`Float`) | 4,4 | 1,4–1,7 | 300×300, 50 steg |
| bintrees (klasser, allokering) | 1,3 | 0,9 | 20 trær av dybde 16 |
| nbody (klasser med `Float`-felt, array) | 45,5 | 2,8 | 200 000 steg, fem legemer |
| spectral-norm (`Float`, funksjonskall, array) | 7,4 | 2,6–3,0 (1,2–1,5 mot Rust med overflow-sjekk) | n = 400, ti runder |
| dispatch (enum, `match`, metodekall) | 1,6 | 1,1 (D150: deling med konstant blir multiplikasjon) | ti millioner kall |
| dict (`[Int: Int]`, 100 000 innsettinger, 5 003 nøkler) | 670 | 1,6 | D145: hash-indeks; D148: ingen valgfri-boks, oppdatering på stedet |
| strings (`s += …` 16 000 ganger, `splitt`, `inneholder`) | 340 | 1,4–1,5 | rettet i D143: `+=` utvider på stedet når ingen andre eier teksten |

«Første måling» for fib, collatz, primes og mandelbrot er før noen forbedring (`opt.rs` fantes ikke). For bintrees, nbody og spectral kom programmene til senere, så tallet er fra første kjøring etter at de var skrevet (etter de første forbedringsrundene); nbody var da 45× fordi hvert `k[i].x` telte referanser opp og ned to ganger.

Småkjernene i WAT (`perf_x86`, direkte WASM → maskinkode uten Varde-kompilatoren): hash_xs 1,00, memory_xs 1,05, recursion 1,8. `hash` og `memory` (med en lineær kongruens) viser 8× og 2,2×, men Rust/LLVM regner ut den lineære kongruensen på forhånd, så det tallet er misvisende; xorshift-variantene (`hash_xs`, `memory_xs`) er den ærlige målingen.

## 3. Hva som ble gjort (rangert etter virkning)
1. **Telle-opphevelse (`rc.rs`)**: `retain` og `release` av samme objekt med bare lastinger imellom fjernes. nbody 45× → 11×.
2. **Bruk av x86-64s overflow-flagg**: Vardes sjekkede `Int`-regning kom som lange sekvenser (xor/og/sammenligning, eller deling for multiplikasjon). Mønsteret kjennes igjen (som hjelpefunksjon, som sekvens i en blokk, og som greiner for multiplikasjon) og blir `add`/`sub`/`imul` + `jo`. fib 3,4 → 2,6, spectral 5,3 → 2,9.
3. **Flyttallsregistre** (`xmm6`–`xmm13`) i stedet for stakkplasser. mandelbrot 4,2 → 1,6.
4. **Registertildeling**: ingen hjemmeplass til tall ingen definerer (en feil som spilte reelle verdier til stakken), spill etter vekt (løkkedybde), kopihint. fib 3,4 → 2,6, collatz 3,0 → 2,4.
5. **Styrkereduksjon**: `x % 2 == 0` blir `x & 1 == 0`, deling med toerpotens blir skift, ubrukte divisjoner med konstant fjernes. collatz 2,4 → 1,8.
6. **Felles delutrykk og kjente greiner (`cse.rs`)**: samme grensesjekk og samme lasting regnes ikke ut to ganger. nbody 11× → 6,7×.
7. **Typet minne, to-adresse flyttall, register-overtakelse (D146, D147)**: `cse` beholder lastinger over lagre som ikke kan overlappe; resultatet deler register med en døende operand; multiplikasjons-overflow bruker OF. nbody 6,7 → 4,1, collatz 1,8, spectral 3,0.
8. **Ordbok uten valgfri-boks (D148)**: `d[k] ?? x` og `d[k] = v` uten allokering, oppdatering av par på stedet ved RC = 1. dict 8,0 → 2,6 ms.
9. **Færre grensesjekker (D149)**: en sjekk som allerede er passert for samme register og samme eller større utstrekning hoppes over (bare innen én kjede av blokker med én inngang), og adressen bygges med to instruksjoner mindre. nbody 4,0 → 3,1.
10. **Deling med konstant (D150)**: signert `div`/`rem` med konstant som ikke er toerpotens blir høy multiplikasjon med magisk tall. dispatch 1,6 → 1,0–1,1.
11. **Kompakte `Bool`-tabeller og fjerning av ulest innlasting (D151)**: `[Bool]` bruker 1 byte per element (DROP-ord −2); ulest `Load` fjernes i den typede lowering-en. primes 5,3 → 2,8 (40 → 23 ms).
12. **Fyll i maskinkoden (D152)**: last rett i resultatregisteret, register-deling for løkkevariabler og blokkparametere (`mov r9,r13; add; jo; mov r13,r9` blir `add r13,r14; jo`), hopp over tomme videresendingsblokker, én grensesjekk for en rekke lastinger gjennom samme register. Målt som instruksjoner per kjøring (callgrind, deterministisk fordi tidtakingen på den delte maskinen svinger mer enn forbedringene): primes 390 M → 313 M, collatz 623 M → 503 M, dispatch 588 M → 537 M, nbody 470 M → 423 M, spectral 406 M → 380 M.
13. **Små ting**: `eqz(a<b)` blir `a>=b` så greinen er ett `cmp`+`jcc`; konstanter som direkte operander; to-adresse ALU; grensesjekk ut av veien; parallelle kopier i stedet for push/pop; funksjoner krympes før inlining.

## 4. Hva som gjenstår (og hvorfor)
- **Typet minne (gjort som valgfritt mål i D146; nbody 6,7× → 4,1× sammen med to-adresse flyttallskode).** Opprinnelig forsøk: Hvis en `Float`-lagring ikke slo ut lagrede `Int32`-lesninger (array-lengde, peker) i CSE, ble nbody 35 % raskere. Det er usant for vilkårlig WASM (en modul kan skrive `f64` og lese bytene som `i32`), så forsøket er rullet tilbake. Skal det gjøres, må det være et eksplisitt valg («modulen er laget av Varde-kompilatoren, og alle spor skriver og leser samme type») som drivere setter, med bevis for at lowering-en alltid følger det. Gjort i D146 som `lower_x86_64_typed`, med korpustest typet mot vanlig.
- **dict (rettet, D145).** Var ≈ 650× fordi en ordbok er en liste av par med lineært søk. Nå har ordbøker med `Int`- eller `String`-nøkkel en hash-indeks som bygges ved første oppslag og ligger i `WEAK`-ordet i array-blokkens header (arrayer er aldri `weak`-mål); resultat 5×. Andre nøkkeltyper søkes fortsatt lineært.
- **primes 2,8× (var 5,5×; kompakte `Bool`-tabeller i D151)**: det som er igjen er eierskapssjekken per tilordning (last RC og lengde, grensesjekk; ca. 45 instruksjoner per iterasjon i sil-løkka) og `&&` av to sammenligninger via `setcc`/`movzx`. Videre: løft sjekkene ut av løkka (krever at kompilatoren vet at tabellen ikke deles), og la sub-ords lagre ikke slå ut husket 32/64-bit-innlasting i typet modus.
- **nbody 3,0× (var 6,7×, D146; D147 og D149 gir mer)**: hver feltlesing er fortsatt grensesjekk av arrayet, lasting av objektpekeren og lasting av feltet, og et lager av `Float` gjør at alle lastinger etterpå må tas på nytt (`cse` vet ikke at et `f64`-lager ikke kan røre en `i32`-lengde). Rust holder alt i registre. Å få dette ned krever typebasert alias-analyse eller at kompilatoren holder feltene i lokale variabler.
- **fib (rettet i D153: 2,5–3,0× → 1,5×)**: Rust/LLVM ruller ut rekursjonen og halverer kallene. Nå gjør `inline_self` det samme for små funksjoner som bare kaller seg selv: ett nivå, hvert kall byttes med en kopi av kroppen (fire kall i stedet for to; 176 M → 134 M instruksjoner).
- **ARM64**: funksjonelt kjørt (D154: qemu-user i skyen og GitHub-jobben `arm64-native.yml`), men Varde-programmene er ikke tidsmålt der (perf-riggen kompilerer bare for x86-64; qemu-tid sier ingenting). GitHub-jobben kjører kjernebenchmarken `just bench` (hash, memory, recursion mot Rust) og skriver tallene i sammendraget. Den portable delen av optimereren (konstantfolding, inlining, `rc.rs`, `cse.rs`) gjelder også der; overflow-flagget og `xmm`-registrene er bare x86-64. Kommandoen Oliver må kjøre på en ARM64-maskin: `just perf` (de ignorerte testene hopper over når arkitekturen er feil, så ARM64-måling krever en egen driver; ikke skrevet).

## 5. Forbehold
- Rust-programmene bruker `i64` uten overflowsjekk i `--release`; Varde sjekker hver `Int`-operasjon og feller ved overflow. Forholdstallene i første kolonne måler derfor delvis en språkforskjell, ikke bare kodekvalitet. Til de seks heltallsprogrammene (fib, collatz, primes, spectral, dict, dispatch) finnes en Rust-baseline med `checked_*` (siste kolonne i riggen); for de fire flyttalls- og klasseprogrammene (mandelbrot, bintrees, nbody, strings) er det ingen heltallsregning å sjekke, så der er første kolonne det ærlige tallet.
- Små programmer (5–50 ms) er støyfølsomme. Tallene over er beste av tre kjøringer; spredningen er opptil ±30 % (nbody 24–50 ms med samme kode).
- Målet i planen (alle innen 1,5×, de fleste innen 1,25×) er ikke nådd: mot vanlig Rust er fem programmer innen 1,5× (fib, mandelbrot, bintrees, dispatch, strings), dict og collatz ligger på 1,4–1,8, og tre er langt unna: primes 2,4×, nbody 2,8×, spectral 2,4–2,8× (mot Rust med overflow-sjekk er primes 1,7–2,2, spectral 1,2–2,1). Bare bintrees og dispatch er innen 1,25×. Årsakene står i §4.

## 6. Sikkerhet
Alle nye passer har tester mot tolken, og for hver ble en feil plantet og sett fanget (D142). Hele `cargo test -p varde-aot` (21 testfiler), `clippy -D warnings` og `just x86-static`/`x86-native` er grønne etter siste endring (se `docs/logg-natt.md`).

## 7. Uavhengig vurdering (P4, første runde)
En fersk revisor kjørte testene selv (`cargo test -p varde-aot`: 21 filer grønne; clippy og fmt rene), målte på nytt (tabellen reproduseres innen støyen), plantet feil i ny kode og leste diffen mot taggen `v10`. Karakterer (1–6): **riktighet og teststyrke 4, ærlighet i dokumentene 4, ytelse mot målet 3, ingeniørkvalitet 4, samlet 4.**

Funn og hva som er gjort:
- Plantede feil som ingen test fanget: 32-bit `imul` og `add`/`sub` byttet i overflow-testen, feil bredde i `load_width` (8 og 16 bit), `sub` behandlet som kommutativ i flyttallskoden. Rettet: tre nye tester (`overflow_tests_with_register_operands_match_checked_arithmetic`, `a_remembered_load_of_every_width_is_dropped_by_an_overlapping_store`, flyttallstesten) og den døde `swap`-grenen i `float_arithmetic` er fjernet. Alle plantene er satt inn på nytt og fanges nå (unntatt `sub`-kommutativ, som ikke lenger kan skje fordi grenen er borte).
- Dokumentene: gammel P3-linje om ordbok, «fire innen 1,8×» (er fem), støy ±5 % mot ±10–15 %, bintrees i STATE, og at tabellen er målt med den typede lowering-en. Rettet.
- ARM64 (D154): hele `varde-aot` kjørt under qemu og på GitHub; det fant og rettet en ekte feil (`memory.copy`/`memory.fill` med spilte operander) som x86 aldri viste. Ikke gjort: ARM64-tidsmåling av de ti Varde-programmene (perf-riggen er bare x86-64; `arm64-native.yml` gir bare kjernetallene fra `just bench`); en `Vec<i64>`-variant av primes; gjenkjenningen av sjekket aritmetikk er probe-basert (restrisiko dokumentert i D147).

## 8. Andre uavhengige vurdering (P4, runde 2, etter D152)
Karakterer fra en fersk revisor som kjørte testene selv: **riktighet og teststyrke 4, ærlighet i dokumentene 4, ytelse mot målet 3, ingeniørkvalitet 4, samlet 4.** Revisoren bekreftet instruksjonstellingene i D152 eksakt (callgrind), fant ingen svekkede tester, og fant:
- En ekte feil i `lookahead_extent` (D152): når den første lastingen skriver over sitt eget adresseregister (`x = load [x]`), gjaldt den felles grensesjekken feil verdi, så et gyldig program kunne få en falsk grensefeil. Rettet (D153) og dekket av en emulatortest.
- Plantede feil som ingen hurtigtest fanget (forhåndssjekk forbi et kall og forbi et lager gjennom et annet register, blokkparameter som arver sjekker, `own_end`-vakten). Rettet i D153: fem nye tester, alle plantene fanges nå.
- Dokumentfeil: fib-tallet var ikke reprodusert, to utdaterte setninger om `checked`-baseline og kompakte `Bool`-arrays, støyen var undervurdert, tabelloverskriften sa D151. Rettet i denne versjonen.
- Det som skal til for 5 på ytelse etter revisoren: alle programmer innen 1,5× av vanlig Rust (eller 1,25× av Rust med overflow-sjekk). Gjenstår: primes (eierskapssjekk og grensesjekker per tilordning ca. 33 instruksjoner i sil-løkka), nbody og spectral (løfting av tabell- og objektlastinger ut av løkker, typebasert alias-analyse), ARM64 på ekte maskinvare, og at AOT faktisk kobles inn i CLI-en så den målte konfigurasjonen (typet lowering) er den som leveres.
