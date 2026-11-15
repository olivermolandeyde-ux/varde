STATUS: CONTINUE

- **Milepæl:** V6 er ferdig, merget til `main` og tagget `v6`. V7 (AOT) er neste, med plan i `docs/milestones/v7.md`
- **Oppgave:** 1 i `docs/milestones/v7.md`: kraten `varde-aot` (`no_std` + `alloc`, ingen avhengigheter) med sin egen mellomrepresentasjon og `just nostd`-bygg for `x86_64-unknown-none` og `aarch64-unknown-none`
- **Sist gjort:** V6 fullført: `wasmi` er ute, alle Varde-tester kjører på `varde-wasm`, og det offisielle spec-korpuset gir **646 malformed, 800 invalid, 99 moduler, 6870 `assert_return` og 157 `assert_trap` uten feil**. `just ci` grønn (52 testsuitter, fuzz, benchmarks, langsomme tester). Rapport i `docs/reports/v6.md`
- **Neste steg:** Skriv `crates/varde-aot` med dekodet modul inn, grunnblokker og en enkel registerfordeling ut. Første akseptansetest: `varde-aot` bygger for begge mål, og en liten modul gir samme resultat i en AOT-kjøring som i tolken. ARM64-maskinen finnes ikke på denne Macen (`qemu-user` mangler, D4); skriv beslutningen om hvordan V7-akseptansen for den arkitekturen skal bevises i `docs/decisions.md` før backendene skrives
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; V7 må løse det (D4): enten be Oliver installere `qemu`, eller bevise ARM64-backenden med en egen test som sammenligner kodestrengen mot kjente instruksjoner.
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

<!-- SPDX-License-Identifier: Apache-2.0 -->
