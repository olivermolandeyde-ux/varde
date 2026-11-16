STATUS: CONTINUE

- **Milepæl:** V7 AOT (V0–V6 ferdige og tagget). Oppgave 1–7 ferdige: alle 40 kjøretestene er like tolken gjennom AOT-koden
- **Oppgave:** 8 i `docs/milestones/v7.md`: spec-korpuset med AOT på begge arkitekturer. x86-64 har nå samme opkoder som ARM64; igjen er en x86-vei i driveren (i dag hopper `tests/run.rs` over på andre arkitekturer)
- **Sist gjort:** x86-64 fikk `extend*_s`, `promote`/`demote`, `select` med flyttall og de fire avrundingsopkodene (SSE4.1) med fire nye emulatortester, og emulatoren fikk en hel-modul-driver (`every_run_test_matches_the_interpreter_on_x86`) som kjører `tests/run` på x86-kode — den er `#[ignore]`-merket til emulatoren er komplett. Tidligere i runden: `Return` på ARM64 la resultatene på stakken i rekkefølge og leste dem tilbake fra bunnen, så flerverdi-kall fikk resultatene speilvendt — det var derfor `Int("42")` ga 1 (det var `ok`-flagget). x86 gjorde det riktig. Etter rettelsen er alle 40 kjøretestene like tolken gjennom AOT. Tidligere i runden: indeksfeilen i `call_indirect` (indeksen ligger øverst), `extend*_s`, `select` med flyttall, `demote`/`promote` og `ceil`/`floor`/`trunc`/`nearest` på ARM64. 78 tester grønne
- **Sist gjort:** fant og rettet at `select` på heltall valgte feil verdi (`cmovne` med `b` der `a` skulle vunnet), så `rt_bool_to_str` skrev `false` for alle boolske uttrykk; `strings.varde` er grønn på x86 og testen `select_picks_an_int_by_condition` fanger feilen.
- **Neste steg:** x86 henger på `for x in ["a", "b"] { }` (rekursjon i referansetellingen, vist med `rip`-sporing); lag et minimalt program, finn kallet og sammenlign med ARM64. Deretter resten av `docs/STUBS.md`, så spec-korpuset (oppgave 8)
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
- Emulatoren i `tests/emu.rs` skiller minne fra ramme på basisregisteret: `[rbp]`/`[rsp]` er rammen, `[r15]` er instansen, alt annet er lineært minne. Den setter selv ord 1 i instansen til minnets størrelse; glemmer du det, felter hver grensesjekk. Den bruker base 0 som standard – grensesjekken må derfor også testes med en base som ikke er null, ellers skjules feil av typen «absolutt adresse sammenlignet med størrelsen».
- Hele Varde-programmer kan ennå ikke kodes: flyttall og `call_indirect` mangler (se `docs/STUBS.md`). Koderen testes derfor på håndbygd IR.
- `call_indirect` er på plass (D47), tabellen fylles av `runtime::layout` (D48), `f64` kodes på begge arkitekturer (D49, D50) og importerte funksjoner kalles gjennom vertskalltabellen (D51). de fire avrundingsopkodene og `f32`-konverteringene mangler fortsatt, så hele Varde-korpuset kan ennå ikke kodes.

<!-- SPDX-License-Identifier: Apache-2.0 -->
