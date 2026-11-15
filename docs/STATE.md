STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget). Oppgave 1–12 er ferdige
- **Oppgave:** 13 i `docs/milestones/v6.md`: rapporten `docs/reports/v6.md`
- **Sist gjort:** Oppgave 3 ferdig. `crates/varde-wasm/tests/support/wast.rs` leser `.wast`-syntaksen og `tests/support/wat.rs` assemblerer tekstmodulene til binærformat med vår egen kode (typer, funksjoner, minne, globale, data, eksport og hele MVP-instruksjonssettet). Korpuset i `tests/spec/` er 38 filer fra `WebAssembly/spec/test/core` (Apache-2.0). Resultat: **646 `assert_malformed` avvises, 800 `assert_invalid` avvises, 99 moduler lastes, 6870 `assert_return` og 157 `assert_trap` gir riktig svar, 0 feil**. 1676 saker hoppes over og er ført i `docs/STUBS.md` (import/tabell/element, referansetyper/SIMD, flerverdi-blokker, `module quote`).
- **Feil i motoren som korpuset fant, alle rettet:** memarg-flagg ≥ 0x80 ga ikke «malformed» (`BadMemArgFlags`); justering over naturlig justering ble godtatt (`AlignmentTooLarge`); minnegrenser over 65536 sider og min > max ble godtatt (`BadMemoryLimits`); `sqrt` (Newton) bommet på siste bit og er nå en eksakt heltallsrot med én avrunding; `trunc`/`ceil`/`floor` mistet fortegnet på null, og `trunc` av NaN gir nå `Trap::InvalidConversion`.
- **Neste steg:** Skriv `docs/reports/v6.md`: hva som ble bygget, bevisene (tallene over, benchmark 26,04 ms mot 10,88 ms for `wasmi`, alle kjøretester på egen motor), kjente svakheter og karakter per oppgave. Kjør `just ci` i bakgrunnen, les loggen, merge til `main`, tagg `v6` og start V7 (AOT for x86-64 og ARM64). Sjekk først at `just check` og `just nostd` fortsatt er grønne.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`; en seksjon kan bare forekomme én gang (custom unntatt); memarg-justeringen har flaggbiter over bit 5, og tekstformatet kaller dem «malformed».
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.
- `.wast`-korpuset har tekstmoduler med `(type $t)` som kan komme etter funksjonen; assembleren løser derfor typebruk i en egen runde før kroppene kodes, og en type som fører med seg parametre gjør dem til lokale 0..n.

<!-- SPDX-License-Identifier: Apache-2.0 -->
