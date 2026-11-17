STATUS: CONTINUE

- **Milepæl:** V8 verktøy er ferdig, merget til `main` og tagget `v8` (V0–V7 er også tagget). Neste milepæl er V9 Varde 1.0
- **Oppgave:** V9: kompilatoren kompilert til WASM og kjørt på vår egen motor (self-hosting), utviklerdokumentasjon på norsk og engelsk, språkguide og app-mal
- **Sist gjort:** V8 lukket. `varde lsp` svarer med fullføring, gå-til-definisjon og compilerens egne feil over UTF-16-posisjoner, med egen JSON-kode og ingen nye avhengigheter. `varde pkg` lager `.tindrapp` med manifest fra `uses`-linjene og en deterministisk `varde.lock`. Apper eksporterer `render`, og `App::reload` bytter visningskoden mens heapen og de globale verdiene beholdes (kontrakt 0.6, D62–D64). `just ci` er grønn i sin helhet; benchmark står på 1,25 / 1,28 / 1,92x
- **Neste steg:** `docs/milestones/v9.md` med 5–15 oppgaver og navngitte akseptansetester, så kartlegge hva i kompilatoren som bruker `std` og hvordan `varde build` kan bygges som WASM og kjøres på `varde-wasm`
- **Blokkert:** ingenting. Kjente hull: `varde pkg` pakker én fil uten avhengighetsgraf, hot reload krever lik datalayout, x86-64-backenden bruker fortsatt stakken for egne kall (D61 gjelder ARM64), og x86-64 kan ikke times på denne maskinen (D41)

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke; D41 sier at x86-64-koden bevises med vår egen emulator i testkoden (`crates/varde-aot/tests/emu.rs`), og ARM64 kjøres direkte.
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`; en seksjon kan bare forekomme én gang (custom unntatt); memarg-justeringen har flaggbit over bit 5, og tekstformatet kaller dem «malformed».
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.
- `.wast`-korpuset har tekstmoduler med `(type $t)` som kan komme etter funksjonen; assembleren løser typebruk i en egen runde før kroppene kodes, og en type som fører med seg parametre gjør dem til lokale 0..n.
- Spec-korpuset er 38 filer i `tests/spec/` (Apache-2.0, data). Hoppene (1 676 saker) er ført i `docs/STUBS.md`; ikke fjern dem uten å utvide motoren.
- Varde-genererte moduler har *flere* funksjoner med én parameter (runtime-hjelpere), så tester som leter etter «funksjonen» må velge på mer enn parameterantallet. Kall kan ha flere resultater (tupler), og `varde-aot` skriver derfor flere målregistre per instruksjon.
- I x86-64-koderen: hoppet etter `br`, `br_if` og hver `br_table`-arm må komme etter parameterkopiene, ellers faller kontrollen gjennom til neste blokk i rekkefølgen. `cmp` skal ikke skrive tilbake – den setter bare flagg.
- Registerfordelingen: teller man alle bruk som «oppover eksponerte», blir alt levende tilbake til inngangsblokken og alt spilles. `rax`, `rcx`, `rdx`, `r11` er skrap, `r15` er instans, `rbp` er ramme – ni allokerbare heltallsregistre.
- Emulatoren i `tests/emu.rs` skiller minne fra ramme på basisregisteret: `[rbp]`/`[rsp]` er rammen, `[r15]` er instansen, alt annet er lineært minne. Den setter selv ord 1 i instansen til minnets størrelse; glemmer du det, felter hver grensesjekk. Den bruker base 0 som standard – grensesjekken må derfor også testes med en base som ikke er null, ellers skjules feil av typen «absolutt adresse sammenlignet med størrelsen».
- Hele Varde-korpuset kan nå kodes. Det som gjenstår er grenser for vertskall (flyttall, flere resultater, mer enn seks argumenter) og ytelse, ikke manglende opkoder (se `docs/STUBS.md`).
- `call_indirect` er på plass (D47), tabellen fylles av `runtime::layout` (D48), begge flyttallbreddene kodes på begge arkitekturer (D49, D50, D54), importerte funksjoner kalles gjennom vertskalltabellen (D51), og alle konverteringene er komplette (D53, D55).
- AOT-driveren for korpuset er `crates/varde-aot/tests/spec.rs`: 6 870 `assert_return`, 157 `assert_trap`, 3 122 hoppet over, 0 feil på begge arkitekturer. Den kjøres av `cargo test --workspace` (ca. 23 s for x86-64-emulatoren). Hoppene er asserts uten en modul backenden bygde, `table`-felt, `module quote` og post-MVP-instruksjoner.
- Fuzzdriveren `crates/varde-aot/tests/fuzz.rs` sammenligner AOT mot tolken. Generatoren der er det tette fôret (alle programmer gyldige); bytemutantene er det brede (ca. 7 % gyldige). Sammenligningen godtar ulik NaN-payload, og hopper over moduler med import, `start` eller `memory.grow` (se `docs/STUBS.md`).
- Ytelse: målekommandoen er `cargo test --release -q -p varde-aot --test bench -- --ignored --nocapture`; gaten ligger i `crates/varde-aot/tests/bench.rs` og skal ikke endres. Mål én endring om gangen og disassembler med `otool -tV` før du tror på et tall. Release-krasj i JIT-testen som også finnes på `0b76d5c` er pre-eksisterende; reproduser med `--release` før du peker på siste commit. Testdriverens kallkontekst (resultatpar, mål, instans, argumentmatrise) må eies i én `Box` som sendes som ekte peker – ellers behandler optimaliseringen den som død, og det krasjer bare i release.
- Tanken bak AOT-koden på ARM64: argumenter i `x0`–`x5` og `d0`–`d5`, resten på stakken i 16-byte spor, resultater i de samme registrene, alle allokerbare registre callee-saved, rammen lagret med `stp`/`ldp` (D61). Konstanter brettes inn i operanden der ISA-en har et immediate (D60), og konstanttabellen nøkles på antall definisjoner, ikke på register.
- LSP-en teller kolonner i UTF-16-kodeenheter, ikke byte eller tegn: `æøå` er én, emoji to (D62). Testen `lsp::diagnostics_follow_the_text_and_count_utf16` låser det. Dokumenter synkroniseres fullt (`change: 1`).
- Pakkeformatet er `VARDEPKG` + formatbyte 1 + u32 liten-ende manifestlengde + JSON + WASM (D63). Håndtall i manifestet: logg 1, appens vindu 2, så `uses` i kilderekkefølge; tjenester starter på 2. `varde.lock` har FNV-1a-64-fingeravtrykk, ikke kryptografi, og ingen avhengighetsgraf ennå.
- Hot reload krever at data-segmentene slutter på samme offset, likt antall globale verdier og lik minnestørrelse; ellers avviser `App::reload` byttet (D64). Ventende vertsoperasjoner blokkerer også. Apper eksporterer `render`, som tegner på nytt uten å initialisere; `start` gjør begge deler.

<!-- SPDX-License-Identifier: Apache-2.0 -->
