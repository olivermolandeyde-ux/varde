STATUS: CONTINUE

- **Milepæl:** V7 AOT (V0–V6 ferdige og tagget). Oppgave 1–7 ferdige: alle 40 kjøretestene er like tolken gjennom AOT-koden på ARM64; på x86-64 er 35 av 40 grønne gjennom emulatoren
- **Oppgave:** 7 er ikke helt lukket: fire av de 40 programmene feiler fortsatt på x86-64 (se `docs/STUBS.md`). Etter det: oppgave 8, spec-korpuset med AOT på begge arkitekturer.
- **Sist gjort:** emulatoren rydder nå SSE-flaggene når `83 /7` setter heltallsflagg, så hopp etter en flyttallssammenligning tar riktig gren; det ga riktig utskrift av flyttall og gjorde 35 av 40 kjøreprogrammer grønne på x86-64. Stegbudsjettet er hevet til 40 millioner, og den nye testen `an_integer_branch_ignores_earlier_float_flags` fanger feilen.
- **Neste steg:** `let o: String? = nil` + `print("x")` gir `objects still alive after main: -1` på x86, mens samme program med `Int? = 5` eller to `print` er rent: det er én `free` for mye i `rt_release`, og registerbruken avgjør når det slår til. Finn den i IR-en og sammenlign med ARM64. Deretter unntaksveien i `throw_midway` og felle 1 i `fuzz_finds`.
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
