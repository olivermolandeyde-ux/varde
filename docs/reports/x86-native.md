<!-- SPDX-License-Identifier: Apache-2.0 -->
# Rapport: nativ x86-64-verifisering (D85)

**Kort svar: ingen x86-64-instruksjon fra Varde er kjørt nativt i denne oppgaven.** Maskinen kan ikke kjøre x86-64. Det som er gjort er (1) et nativt testverktøy som er bygget og vises som *ignorert* her, og (2) en statisk kontroll der LLVM dekoder koden vi genererer. Ingen av dem er nativ kjøring, og rapporten påstår ikke det.

## Maskin og miljø
| | |
|---|---|
| Maskinvare | Apple M5 (`Mac17,4`), arm64 |
| OS | macOS, Darwin 27.2.0 |
| Rust | 1.99.1, vert `aarch64-apple-darwin` |
| Rosetta 2 | ikke installert: `arch -x86_64 /usr/bin/true` gir «Bad CPU type in executable»; `sysctl.proc_translated` = 0 |
| Installerte Rust-mål | `aarch64-apple-darwin`, `aarch64-unknown-none`, `wasm32-wasip1`, `x86_64-unknown-none` (uten std, kan ikke kjøre tester). **Ikke** `x86_64-apple-darwin`. |
| Containere/emulering | ingen Docker, Podman, qemu eller Lima |
| CI | ingen CI-konfigurasjon i repoet (`.github` finnes ikke), ingen `origin` |
| Verktøy tilgjengelig | `clang` (kan assemblere x86-64), `llvm-objdump` (dekoder x86-64) |

Konklusjon: det finnes ingen eksisterende x86-64-løper eller testmiljø som kan brukes. Den eneste veien til x86-64-kjøring her er Rosetta 2 (som er *oversettelse*, ikke nativ maskinvare), og den kan ikke installeres uten administratorrettigheter (`sudo` er forbudt, og lisensen må godtas av Oliver).

## Eksisterende infrastruktur
- ARM64: `tests/support/aarch64.rs` og `tests/jit.rs` kjører generert kode nativt (anonym `mmap` for skriving, `mprotect` til lesbar+kjørbar, `sys_icache_invalidate`, trampoliner i maskinkode, ekte instansoppsett). Der går W^X i to steg og ingen side er skrivbar og kjørbar samtidig.
- x86-64: bare emulatoren (`tests/support/emu.rs`, D41), skrevet mot manualen av oss selv.
- Det fantes ingen x86-64-eksekveringsvei, så den er bygget (se under).

## Hva som ble bygget
1. **Nativt testverktøy** (`crates/varde-aot/tests/native_x86.rs`, 8 tester):
   - `Exec`: mapper generert kode og stubbene, skriver først, så `mprotect` til lesbar+kjørbar.
   - `tramp` (maskinkode): går inn som en vert (ekstern stakkonvensjon, argumentene pushet, `r15` = instansen), med valgfri skjev stakk (0 eller 8 byte), forhåndssatte `rbx/r12/r13/r14`, og skriver tilbake `rax`, `xmm0`, `rbx/r12–r15`, `rbp` og `rsp`.
   - `host_add` og `host_grow` (maskinkode): sjekker selv `rsp`-justeringen ved inngang, teller kall (instansord 16) og feiljusterte kall (ord 17), bruker stakk under egen ramme, og overskriver `rcx, rdx, rsi, rdi, r8–r11`, `xmm0–xmm15` og flaggene.
   - Stubbene er skrevet i assembler (`tests/native/x86_stubs.s`), assemblert av LLVM og sjekket inn som byte (`x86_stubs.rs`, generert av `gen_x86_stubs.sh`), slik at vertssiden er uavhengig av koderen vi tester.
   - Testene: trampolinen alene; eksterne kall for alle signaturer (0 til mange stakkargumenter, heltall og flyttall, begge grenser, vert justert og skjev); `r10` og alle allokerbare registre levende over vertskall og `memory.grow`; nestede rammer; interne kall med stakkargumenter; indirekte kall gjennom tunk; rekursjon med eksternt kall på hvert nivå; trap og stakkgrense på den ekte stakken.
   - Alle er `#[ignore]` på alt som ikke er x86-64 Unix og vises som «ignored». `just x86-native` skriver eksplisitt at ingenting ble kjørt nativt. Under Rosetta skriver hver test «TRANSLATED (Rosetta 2): not native hardware».
2. **Statisk LLVM-dekoding** (`tests/x86_disasm.rs`, `just x86-static`, nå i `just ci`). Dette er *ikke* kjøring. Det er en dekoder som ikke deler historie med koderen eller emulatoren:
   - 1 264 funksjoner og 263 663 instruksjoner (ABI-programmene, kjøre- og eksempelkorpusene) dekodet uten én ugyldig instruksjon; dekoderen holder synk til siste byte; hver ekstern og intern inngang vi rapporterer er en instruksjonsgrense.
   - Hvert kall gjennom et register (243 eksterne kallsteder, 118 indirekte) er enten pakket inn i justeringssekvensen fra D84 (`mov rax,rsp; and rsp,-16; sub rsp,16; mov [rsp],rax; call; mov rsp,[rsp]`) eller er et `call_indirect` (lastet fra tabellen).
   - Stubbene stemmer byte for byte med assemblerkilden.
3. De delte IR-byggerne ligger nå i `tests/support/programs.rs` (brukt av `abi.rs` og `native_x86.rs`), slik at emulator og nativ kjøring bruker de samme programmene og modellene. De 9 `abi`-testene er uendret og grønne.

## Hvilke ABI-egenskaper som er verifisert hvordan
| Egenskap | Nativ x86-64 | LLVM-dekoding (statisk) | Emulator |
|---|---|---|---|
| Eksterne vertskall, `memory.grow` | **ikke kjørt** | kallsted pakket inn riktig (243) | bevist |
| `r10` levende over eksterne kall | **ikke kjørt** | – | bevist |
| Stakkjustering ved hvert eksternt kall | **ikke kjørt** | sekvensen finnes ved hvert kallsted | bevist (egen sjekk) |
| Stakkgjenoppretting | **ikke kjørt** | `mov rsp,[rsp]` etter hvert kall | bevist |
| Callee-saved registre bevart | **ikke kjørt** | – | bevist |
| Interne direkte kall, indirekte kall, rekursjon | **ikke kjørt** | indirekte kall gjenkjent (118) | bevist |
| Heltall, flyttall, stakkargumenter | **ikke kjørt** | – | bevist |
| Kodingen er gyldig x86-64 | – | **ja: 0 ugyldige av 263 663** | (egen dekoder) |

Alt som står som «bevist» i emulatorkolonnen er bevist bare der, og emulatoren er skrevet av oss.

## Bruddsjekker (på de testene som kjører her)
| Brudd | Resultat |
|---|---|
| Vertskall uten justering | `every_call_through_a_register_...` feiler |
| En ugyldig byte (`0x06`) i tunken | dekodingstestene feiler |
| Endret stubbkilde (`lea rax,[rsi+7]` → `+8`) | `the_native_test_stubs_match_their_assembly_source` feiler |
De nativtestene er ikke kjørt, så de har ikke fått bruddsjekker.

## Kjente svakheter og risiko
1. **Harnessen er aldri kjørt.** Den kan ha feil i trampolinen, stubbene eller Rust-siden som først viser seg på x86-64. Den er bygget slik at den feiler høyt: tellerne krever at vertsfunksjonene faktisk kjørte, kontrollene sammenligner mot uavhengige modeller, og en krasj teller som feil. Stubbene er dekodet av LLVM og samsvarer med kilden, men semantikken er ikke prøvd.
2. Under Rosetta 2 ville kjøringen være oversatt; stakkjustering og registeroppførsel følger x86-64-semantikken, men det er ikke nativ maskinvare, og harnessen sier fra om det.
3. `just x86-static` krever `clang` og `llvm-objdump` og er nå en del av `just ci`.
4. Dekodingstestene beviser ikke at koden *gjør* det riktige, bare at bytene er gyldige instruksjoner og at kallstedene har sekvensen.

## Slik kjøres det nativt
- Linux x86-64 eller Intel-Mac: `just x86-native` (eller `cargo test -p varde-aot --test native_x86 -- --nocapture`). Begge vises som «native» i testutskriften.
- Apple Silicon (oversatt, ikke nativ): installer Rosetta 2 (`softwareupdate --install-rosetta --agree-to-license`, krever administrator), `rustup target add x86_64-apple-darwin`, så `cargo test --target x86_64-apple-darwin -p varde-aot --test native_x86 -- --nocapture`. Ikke gjort her.
- CI-forslag (ikke lagt inn, ingen `origin`): en GitHub Actions-jobb på `ubuntu-latest` (x86-64) som kjører `cargo test -p varde-aot --test native_x86 -- --nocapture`.

## Resultater
`just check` exit 0. `just ci` exit 0, inkludert `x86-static` (1 264 funksjoner, 263 663 instruksjoner, ingen ugyldige; 243 justerte eksterne og 118 indirekte kallsteder) og ARM64-benchmarken uendret (hash 1,26x, memory 1,30x, recursion 1,33x, mål 2x). `cargo test --release -p varde-aot`: 136 bestått, 0 feilet, 13 ignorert (8 nativ x86-64, 3 dekoding som kjøres av `just x86-static`, 2 benchmarks som kjøres av `just bench`). `just slow` og `just selfhost` hver for seg exit 0. De 8 nativtestene: **ignorert, ikke bestått**.

## Filer
`crates/varde-aot/tests/native_x86.rs`, `tests/x86_disasm.rs`, `tests/native/x86_stubs.s`, `tests/native/x86_stubs.rs` (generert), `tests/native/gen_x86_stubs.sh`, `tests/support/programs.rs` (ny), `tests/abi.rs` (byggerne flyttet), `justfile` (`x86-static`, `x86-native`), `docs/decisions.md` (D85), `docs/STUBS.md`, `docs/journal.md`, `docs/STATE.md`, denne rapporten.
