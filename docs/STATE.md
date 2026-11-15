STATUS: CONTINUE

- **Milepæl:** V7 AOT (V0–V6 ferdige og tagget). Oppgave 1–4 ferdige
- **Oppgave:** 5 i `docs/milestones/v7.md`: ARM64-backend med samme dekning som x86-64
- **Sist gjort:** Grunnblokker (1), registerfordeling (2), x86-64-koderen for heltall, globale, kontrollflyt og kall (3), og minne med grensesjekk (4). Hver `load`/`store` sjekker `adresse + bredde <= [r15+8]` og feller til `ud2`; `memory.size`, `memory.grow` (returnerer -1 uten allokator), `memory.copy` og `memory.fill` er kodet. Bevis: 28 tester i `varde-aot`, hvorav 11 kjører den genererte koden på vår egen x86-64-emulator (`tests/emu.rs`): aritmetikk, forgrening, kall, spilling, globale, ni kombinasjoner av bredde/fortegn, fortegnsutvidelse, feller utenfor minnet, `fill`/`copy` og `size`/`grow`. `just check`, clippy og `just nostd` grønne
- **Neste steg:** ARM64-backenden (oppgave 5) med samme dekning: konstanter, heltallsregning med `w`/`x`-registre, sammenligning, forgrening, kall, globale og minne med grensesjekk. Bruk samme IR, samme kallkonvensjon (argumenter på stakken, resultater i faste registre, alle allokerbare registre callee-saved) og samme instanslayout (`[x?]`-peker i et reservert register, `[+0]` minnebase, `[+8]` størrelse, `[+16]` globale). ARM64 kjøres direkte på denne maskinen, så testene kan kalle den genererte koden uten emulator. Deretter flyttall på begge arkitekturer, `call_indirect` og fellesperren (oppgave 6)
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke; D41 sier at x86-64-koden bevises med vår egen emulator i testkoden (`crates/varde-aot/tests/emu.rs`), og ARM64 kjøres direkte.
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`; en seksjon kan bare forekomme én gang (custom unntatt); memarg-justeringen har flaggbiter over bit 5, og tekstformatet kaller dem «malformed».
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.
- `.wast`-korpuset har tekstmoduler med `(type $t)` som kan komme etter funksjonen; assembleren løser typebruk i en egen runde før kroppene kodes, og en type som fører med seg parametre gjør dem til lokale 0..n.
- Spec-korpuset er 38 filer i `tests/spec/` (Apache-2.0, data). Hoppene (1 676 saker) er ført i `docs/STUBS.md`; ikke fjern dem uten å utvide motoren.
- Varde-genererte moduler har *flere* funksjoner med én parameter (runtime-hjelpere), så tester som leter etter «funksjonen» må velge på mer enn parameterantallet. Kall kan ha flere resultater (tupler), og `varde-aot` skriver derfor flere målregistre per instruksjon.
- I x86-64-koderen: hoppet etter `br`, `br_if` og hver `br_table`-arm må komme etter parameterkopiene, ellers faller kontrollen gjennom til neste blokk i rekkefølgen. `cmp` skal ikke skrive tilbake – den setter bare flagg.
- Registerfordelingen: teller man alle bruk som «oppover eksponerte», blir alt levende tilbake til inngangsblokken og alt spilles. `rax`, `rcx`, `rdx`, `r11` er skrap, `r15` er instans, `rbp` er ramme – ni allokerbare heltallsregistre.
- Emulatoren i `tests/emu.rs` skiller minne fra ramme på basisregisteret: `[rbp]`/`[rsp]` er rammen, `[r15]` er instansen, alt annet er lineært minne. Den setter selv ord 1 i instansen til minnets størrelse; glemmer du det, felter hver grensesjekk.
- Hele Varde-programmer kan ennå ikke kodes: flyttall og `call_indirect` mangler (se `docs/STUBS.md`). Koderen testes derfor på håndbygd IR.

<!-- SPDX-License-Identifier: Apache-2.0 -->
