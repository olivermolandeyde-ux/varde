<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Rapport: nativ x86-64-verifisering (D85)

**Kort svar: de 8 nativtestene er kjørt på ekte x86-64 Linux-maskinvare (GitHub Actions) og alle 8 ble bestått.** Utviklingsmaskinen (Apple M5, arm64) kan ikke kjøre x86-64, så der vises de som *ignorert*. Rapporten skiller tre typer bevis, og de må ikke blandes:

1. **Emulator** (`tests/support/emu.rs`, D41): skrevet av oss, bevist bare der.
2. **Statisk LLVM-dekoding** (`just x86-static`): bytene er gyldige instruksjoner. Dette er ikke kjøring.
3. **Nativ x86-64-kjøring** (nytt, se under): koden kjørt på en ekte x86-64-CPU.

Dette er ikke en uttømmende verifisering av all mulig ABI-oppførsel. Det er åtte navngitte tester med kjente programmer og modeller på én maskintype.

## Nativ x86-64-kjøring (verifisert)
| | |
|---|---|
| Commit | `5a00e6d4993f74ade21f5efda1c883bd7e4d6ab4` (gren `v10`) |
| Kjøremiljø | GitHub Actions, GitHub-vertet Linux-løper (`ubuntu-24.04`) |
| Arkitektur | `x86_64` |
| OS | Linux |
| Rust-mål | `x86_64-unknown-linux-gnu` |
| Kommando | `cargo test -p varde-aot --test native_x86 -- --nocapture` |
| Resultat | **8 bestått, 0 feilet, 0 ignorert** |
| Merking | alle åtte testene skrev `arch=x86_64 os=linux native` |

Resultat per test (alle bestått):
| Test | Resultat |
|---|---|
| `the_native_trampoline_enters_and_leaves_cleanly` | bestått |
| `native_external_calls_are_aligned_for_every_signature` | bestått |
| `native_r10_and_every_live_value_survive_external_calls` | bestått |
| `native_nested_frames_preserve_each_others_registers` | bestått |
| `native_internal_calls_with_stack_arguments` | bestått |
| `native_indirect_calls_through_the_thunk` | bestått |
| `native_recursion_with_an_external_call_per_level` | bestått |
| `native_traps_and_the_stack_limit_work_through_the_thunk` | bestått |

Kilde for tallene: kjøringen på commit `5a00e6d` ble meldt av Oliver. Jeg har ikke selv lest CI-loggen fra denne maskinen (ingen `gh`), så løpe-ID og tidspunkt er ikke ført her. Workflowen er nå utvidet til å sjekke selv at «8 passed; 0 failed; 0 ignored» står i utskriften, slik at et senere løp ikke kan lyse grønt med ignorerte tester.

Det dette viser: harnessen (trampolinen, stubbene og Rust-siden) fungerer på ekte maskinvare, og for programmene i testene holder de ABI-egenskapene under på x86-64 Linux. Dette lukker det som tidligere var risiko 1 («harnessen er aldri kjørt»).

Det dette ikke viser: andre programmer enn de testene bygger, andre OS (Windows/macOS har andre konvensjoner), Tindrs egen inngangskode (ikke sett), og ingen x86-64-tidtaking (D41 er uendret; benchmarken hopper over alt som ikke er ARM64).

## Maskin og miljø (utviklingsmaskinen, der de nativtestene er ignorert)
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
| Egenskap | Nativ x86-64 (Linux, `5a00e6d`) | LLVM-dekoding (statisk) | Emulator |
|---|---|---|---|
| Eksterne vertskall, `memory.grow` | **bestått nativt** | kallsted pakket inn riktig (243) | bevist |
| `r10` levende over eksterne kall | **bestått nativt** | – | bevist |
| Stakkjustering ved hvert eksternt kall | **bestått nativt** | sekvensen finnes ved hvert kallsted | bevist (egen sjekk) |
| Stakkgjenoppretting | **bestått nativt** | `mov rsp,[rsp]` etter hvert kall | bevist |
| Callee-saved registre bevart | **bestått nativt** | – | bevist |
| Interne direkte kall, indirekte kall, rekursjon | **bestått nativt** | indirekte kall gjenkjent (118) | bevist |
| Heltall, flyttall, stakkargumenter | **bestått nativt** | – | bevist |
| Kodingen er gyldig x86-64 | (kjørt uten ugyldig instruksjon) | **ja: 0 ugyldige av 263 663** | (egen dekoder) |

Alt som står som «bevist» i emulatorkolonnen er bevist bare der, og emulatoren er skrevet av oss. «Bestått nativt» gjelder de programmene og modellene de åtte testene bruker, ikke all mulig ABI-oppførsel.

## Bruddsjekker (på de testene som kjører her)
| Brudd | Resultat |
|---|---|
| Vertskall uten justering | `every_call_through_a_register_...` feiler |
| En ugyldig byte (`0x06`) i tunken | dekodingstestene feiler |
| Endret stubbkilde (`lea rax,[rsi+7]` → `+8`) | `the_native_test_stubs_match_their_assembly_source` feiler |
Nativtestene har ikke fått egne bruddsjekker (ingen x86-64-maskin tilgjengelig for å provosere dem frem); de er bevist grønne, ikke bevist følsomme.

## Kjente svakheter og risiko
1. ~~Harnessen er aldri kjørt.~~ Løst: den er kjørt nativt, 8 av 8 bestått. Gjenstår: nativtestene har ikke bruddsjekker (se over), så vi vet ikke hvor godt de fanger en reell feil utover at tellerne krever at vertsfunksjonene faktisk kjørte og at kontrollene sammenligner mot uavhengige modeller.
2. Under Rosetta 2 ville kjøringen være oversatt; stakkjustering og registeroppførsel følger x86-64-semantikken, men det er ikke nativ maskinvare, og harnessen sier fra om det.
3. `just x86-static` krever `clang` og `llvm-objdump` og er nå en del av `just ci`.
4. Dekodingstestene beviser ikke at koden *gjør* det riktige, bare at bytene er gyldige instruksjoner og at kallstedene har sekvensen.

## Slik kjøres det nativt
- Linux x86-64 eller Intel-Mac: `just x86-native` (eller `cargo test -p varde-aot --test native_x86 -- --nocapture`). Begge vises som «native» i testutskriften.
- Apple Silicon (oversatt, ikke nativ): installer Rosetta 2 (`softwareupdate --install-rosetta --agree-to-license`, krever administrator), `rustup target add x86_64-apple-darwin`, så `cargo test --target x86_64-apple-darwin -p varde-aot --test native_x86 -- --nocapture`. Ikke gjort her.
- CI: `.github/workflows/x86-native.yml` kjører på `ubuntu-24.04` (x86-64) og har nå: nativtestene (med krav om 8 bestått, 0 ignorert), `cargo test --release -p varde-aot` og `just ci` (som omfatter `just check`, nostd, fuzz, bench, `just slow`, `just selfhost` og `just x86-static`). Se «Workflow» under.

## Workflow
Utvidet uten å endre Varde-koden. Steg i rekkefølge: checkout av `v10`; fastlåst Rust 1.99.1 med `rustfmt`, `clippy` og målene fra `rust-toolchain.toml`; `clang` og `llvm` (apt) med `llvm-objdump` lagt på PATH (trengs av `x86-static`); `just`; kontroll av `x86_64`/Linux/`x86_64-unknown-linux-gnu`; nativtestene; `cargo test --release -p varde-aot`; `just ci`. `just check`, `just slow` og `just selfhost` kjøres ikke som egne steg fordi `just ci` allerede inneholder dem. Merk at ARM64-benchmarken (`aot_against_rust`) bevisst hopper over alt som ikke er ARM64, så `just bench` på x86-64 måler ikke AOT-hastighet, og at kompileringsbenchmarken (100 000 linjer under 5 s) kjører på en delt løper. Terskler er ikke endret. **Utvidelsen er ikke kjørt ennå** på ekte x86-64; resultatet føres her når løpet er lest.

## Resultater (utviklingsmaskinen, arm64)
`just check` exit 0. `just ci` exit 0, inkludert `x86-static` (1 264 funksjoner, 263 663 instruksjoner, ingen ugyldige; 243 justerte eksterne og 118 indirekte kallsteder) og ARM64-benchmarken uendret (hash 1,26x, memory 1,30x, recursion 1,33x, mål 2x). `cargo test --release -p varde-aot`: 136 bestått, 0 feilet, 13 ignorert (8 nativ x86-64, 3 dekoding som kjøres av `just x86-static`, 2 benchmarks som kjøres av `just bench`). `just slow` og `just selfhost` hver for seg exit 0. Her ble de 8 nativtestene **ignorert, ikke bestått**; nativ kjøring er dokumentert i eget avsnitt over.

## Filer
`crates/varde-aot/tests/native_x86.rs`, `tests/x86_disasm.rs`, `tests/native/x86_stubs.s`, `tests/native/x86_stubs.rs` (generert), `tests/native/gen_x86_stubs.sh`, `tests/support/programs.rs` (ny), `tests/abi.rs` (byggerne flyttet), `justfile` (`x86-static`, `x86-native`), `docs/decisions.md` (D85), `docs/STUBS.md`, `docs/journal.md`, `docs/STATE.md`, denne rapporten.
