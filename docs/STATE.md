STATUS: CONTINUE

- **Milepæl:** V7 AOT (V0–V6 ferdige og tagget; `v6` merget til `main`). Oppgave 1–3 ferdige
- **Oppgave:** 4 i `docs/milestones/v7.md`: x86-64 minne med grensesjekk – alle bredder og fortegn, `memory.size`/`grow`, `memory.copy`/`fill`
- **Sist gjort:** Grunnblokker med virtuelle registre (oppgave 1), registerfordeling med spilling og 16-byte-justert ramme (oppgave 2), og x86-64-koderen for heltall, globale, kontrollflyt og kall (oppgave 3). Kallkonvensjonen er vår egen (D43): argumenter på stakken, resultater i `rax`/`rdx`/`rcx`/`rsi`/`rdi`/`r8`, alle allokerbare registre callee-saved, instanspeker i `r15` (ord 0 = minnebase, 1 = størrelse i byte, 2 og utover = globale). Bevis: `crates/varde-aot/tests/emu.rs` er en egen x86-64-emulator som kjører den genererte koden og gir 42, 17, `max(3,9)=9`, `f0(5)=11`, summen 0..11 = 66 og globale 5 → 6; den fant to feil underveis (manglende hopp etter `br` og globale på feil offset). 23 tester i kraten, `just check`, clippy og `just nostd` grønne
- **Neste steg:** Memory i x86-64-koderen (oppgave 4): `load`/`store` for alle `LoadOp`/`StoreOp` med fortegn og bredder, med grensesjekk mot `[r15+8]` (minnets størrelse i byte) før hver tilgang og en felle til en fellesperre på ubetinget `ud2` inntil oppgave 6. Deretter `memory.size` (størrelse >> 16), `memory.grow` (til kjøretiden i oppgave 7 gir en allokator; inntil da kan den returnere -1, som er lovlig), `memory.copy` og `memory.fill` som byte-løkker. Emulatoren utvides med de samme instruksjonene, og testene kjører `load`/`store` mot en instans med kjent minne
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
- `varde-cli`s utdata drar alltid inn kjøretidshjelpere som bruker minne, så hele programmer kan ikke kodes før oppgave 4. Test koderen på håndbygd IR (`tests/x86.rs`, `tests/emu.rs`) til da.
- I x86-64-koderen: hoppet etter `br`, `br_if` og hver `br_table`-arm må komme etter parameterkopiene, ellers faller kontrollen gjennom til neste blokk i rekkefølgen. `cmp` skal ikke skrive tilbake – den setter bare flagg (feilen slapp gjennom fordi emulatoren gjorde det samme).
- Registerfordelingen: teller man alle bruk som «oppover eksponerte», blir alt levende tilbake til inngangsblokken og alt spilles. `rax`, `rcx`, `rdx`, `r11` er skrap, `r15` er instans, `rbp` er ramme – ni allokerbare heltallsregistre.

<!-- SPDX-License-Identifier: Apache-2.0 -->
