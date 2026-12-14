<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Ytelse: Varde mot Rust på x86-64 (V11-ytelse, P0–P2)

**Status:** måling og første runde med forbedringer. Skrevet av arbeidsøkta, ikke gradert av en uavhengig revisor ennå (det hører til P4).

## 1. Hvordan det måles
- Maskin: skyens x86-64 (4 kjerner), `--release`, kjørt nativt (`crates/varde-aot/tests/support/x86_native.rs`, `native_module.rs`).
- Hele Varde-programmer (`crates/varde-aot/tests/perf/*.varde`) kompileres av Varde-kompilatoren til WASM og så av `varde-aot` til maskinkode. Samme algoritme er skrevet for hånd i Rust (`tests/perf_varde.rs`, `-O`).
- Utdata sjekkes først: begge programmene må skrive samme linje. Så tas minste av fem kjøringer av hver.
- Kommando: `just perf` (kjører både `perf_x86` og `perf_varde`, ignorerte tester). `PERF_ONLY=<navn>` kjører ett program, `PERF_DUMP_DIR=<mappe>` skriver `.wasm`, `.ir` og `.bin` (maskinkode, se den med `objdump -D -b binary -m i386:x86-64 -M intel`).
- Spredningen mellom kjøringer er ca. ±10–15 %, mest på Rust-siden (Rust-tidene for de korteste programmene svinger).

## 2. Resultat (forholdstall Varde/Rust, lavere er bedre)
| Program | Første måling | Nå | Hva det er |
|---|---|---|---|
| fib (rekursjon, `Int`) | 5,5 | 3,1 | `fib(32)` |
| collatz (heltall, deling, løkke) | 8,2 | 1,8 | lengste Collatz-kjede under 300 000 |
| primes (array av `Bool`) | 11,5 | 5,5 | sil til 2 000 000 |
| mandelbrot (`Float`) | 4,4 | 1,6 | 300×300, 50 steg |
| bintrees (klasser, allokering) | 1,3 | 1,0 | 20 trær av dybde 16 |
| nbody (klasser med `Float`-felt, array) | 45,5 | 6,7 | 200 000 steg, fem legemer |
| spectral-norm (`Float`, funksjonskall, array) | 7,4 | 2,9 | n = 400, ti runder |
| dispatch (enum, `match`, metodekall) | 1,6 | 1,6 | ti millioner kall |
| dict (`[Int: Int]`, 100 000 innsettinger, 5 003 nøkler) | 670 | 670 | **ordbok = array av par med lineært søk** |
| strings (`s += …` 16 000 ganger, `splitt`, `inneholder`) | 340 | 1,6 | rettet i D143: `+=` utvider på stedet når ingen andre eier teksten |

«Første måling» for fib, collatz, primes og mandelbrot er før noen forbedring (`opt.rs` fantes ikke). For bintrees, nbody og spectral kom programmene til senere, så tallet er fra første kjøring etter at de var skrevet (etter de første forbedringsrundene); nbody var da 45× fordi hvert `k[i].x` telte referanser opp og ned to ganger.

Småkjernene i WAT (`perf_x86`, direkte WASM → maskinkode uten Varde-kompilatoren): hash_xs 1,00, memory_xs 1,05, recursion 1,8. `hash` og `memory` (med en lineær kongruens) viser 8× og 2,2×, men Rust/LLVM regner ut den lineære kongruensen på forhånd, så det tallet er misvisende; xorshift-variantene (`hash_xs`, `memory_xs`) er den ærlige målingen.

## 3. Hva som ble gjort (rangert etter virkning)
1. **Telle-opphevelse (`rc.rs`)**: `retain` og `release` av samme objekt med bare lastinger imellom fjernes. nbody 45× → 11×.
2. **Bruk av x86-64s overflow-flagg**: Vardes sjekkede `Int`-regning kom som lange sekvenser (xor/og/sammenligning, eller deling for multiplikasjon). Mønsteret kjennes igjen (som hjelpefunksjon, som sekvens i en blokk, og som greiner for multiplikasjon) og blir `add`/`sub`/`imul` + `jo`. fib 3,4 → 2,6, spectral 5,3 → 2,9.
3. **Flyttallsregistre** (`xmm6`–`xmm13`) i stedet for stakkplasser. mandelbrot 4,2 → 1,6.
4. **Registertildeling**: ingen hjemmeplass til tall ingen definerer (en feil som spilte reelle verdier til stakken), spill etter vekt (løkkedybde), kopihint. fib 3,4 → 2,6, collatz 3,0 → 2,4.
5. **Styrkereduksjon**: `x % 2 == 0` blir `x & 1 == 0`, deling med toerpotens blir skift, ubrukte divisjoner med konstant fjernes. collatz 2,4 → 1,8.
6. **Felles delutrykk og kjente greiner (`cse.rs`)**: samme grensesjekk og samme lasting regnes ikke ut to ganger. nbody 11× → 6,7×.
7. **Små ting**: `eqz(a<b)` blir `a>=b` så greinen er ett `cmp`+`jcc`; konstanter som direkte operander; to-adresse ALU; grensesjekk ut av veien; parallelle kopier i stedet for push/pop; funksjoner krympes før inlining.

## 4. Hva som gjenstår (og hvorfor)
- **Typet minne (nbody 6,7× → ca. 4,7× målt som forsøk).** Hvis en `Float`-lagring ikke slo ut lagrede `Int32`-lesninger (array-lengde, peker) i CSE, ble nbody 35 % raskere. Det er usant for vilkårlig WASM (en modul kan skrive `f64` og lese bytene som `i32`), så forsøket er rullet tilbake. Skal det gjøres, må det være et eksplisitt valg («modulen er laget av Varde-kompilatoren, og alle spor skriver og leser samme type») som drivere setter, med bevis for at lowering-en alltid følger det. Ikke gjort.
- **dict ≈ 650× er datastruktur, ikke kodekvalitet (P3).** En ordbok er en liste av nøkkel/verdi-par med lineært søk (`dict_find` i `lower.rs`, merket «ponytail: linear search»); hver innsetting og hvert oppslag ser på halvparten av nøklene, og ordboken er ellers en vanlig array (literal, iterasjon, likhet, kopi-ved-skriving bruker samme oppbygning), så en hash-indeks berører mye. Ikke gjort ennå. `strings` var det andre funnet (340×, `s += t` kopierte hele teksten hver gang); det er rettet i D143 med `rt_str_append` (1,6×).
- **primes 5,5×**: arrayene bruker 8 byte per element også for `Bool`, så en liste på 2 millioner er 16 MB mot 2 MB i Rust; å fylle den tar alene 20 ms mot ca. 2 ms. Utfyllingen (`leggTil`) går gjennom unikhetssjekk (er arrayen kun eid av oss?) og vekst. Løsningen ligger i kompilatoren/runtimen (kompakte elementer, og utløfting av unikhetssjekk (er arrayen kun eid av oss?)en ut av løkker), ikke i `varde-aot`.
- **nbody 6,7×**: hver feltlesing er fortsatt grensesjekk av arrayet, lasting av objektpekeren og lasting av feltet, og et lager av `Float` gjør at alle lastinger etterpå må tas på nytt (`cse` vet ikke at et `f64`-lager ikke kan røre en `i32`-lengde). Rust holder alt i registre. Å få dette ned krever typebasert alias-analyse eller at kompilatoren holder feltene i lokale variabler.
- **fib 3,1×**: Rust/LLVM gjør rekursjonen om til en løkke med utrulling (omtrent halvparten av kallene forsvinner); den ligger utenfor det en peephole-optimerer tar.
- **ARM64**: ikke målt (kan ikke kjøres i skyen). Den portable delen av optimereren (konstantfolding, inlining, `rc.rs`, `cse.rs`) gjelder også der; overflow-flagget og `xmm`-registrene er bare x86-64. Kommandoen Oliver må kjøre på en ARM64-maskin: `just perf` (de ignorerte testene hopper over når arkitekturen er feil, så ARM64-måling krever en egen driver; ikke skrevet).

## 5. Forbehold
- Rust-programmene bruker `i64` uten overflowsjekk i `--release`; Varde sjekker hver `Int`-operasjon og feller ved overflow. Forholdstallene måler derfor delvis en språkforskjell, ikke bare kodekvalitet. En rettferdigere Rust-baseline med `checked_add` er ikke laget.
- Små programmer (5–50 ms) er støyfølsomme. Tallene over er fra tre kjøringer av hele tabellen; spredningen er innen ±5 % for Varde-siden.
- Målet i planen (alle innen 1,5×, de fleste innen 1,25×) er ikke nådd: av ti programmer er fire innen 1,8×, tre over 5× (primes, nbody, og de to datastrukturproblemene dict og strings langt over).

## 6. Sikkerhet
Alle nye passer har tester mot tolken, og for hver ble en feil plantet og sett fanget (D142). Hele `cargo test -p varde-aot` (21 testfiler), `clippy -D warnings` og `just x86-static`/`x86-native` er grønne etter siste endring (se `docs/logg-natt.md`).
