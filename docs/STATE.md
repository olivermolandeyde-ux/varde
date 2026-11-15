STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 3 i `docs/milestones/v6.md`: offisiell `.wast`-leser og testkorpus. Den binære delen kjører; tekstformatet (WAT) gjenstår
- **Sist gjort:** Egen `.wast`-leser i `crates/varde-wasm/tests/spec.rs` (kommentarer, strenger med `\xx`/`\u{...}`, S-uttrykk) og det offisielle korpuset i `tests/spec/` (Apache-2.0): `binary.wast`, `custom.wast` og fire `utf8-*`-filer. **644 `assert_malformed` kjøres og avvises**, 21 binærmoduler validerer, 183 tekstmoduler telles som hoppet over. Leseren fant en ekte dekoderfeil: to seksjoner med samme id ble godtatt fordi sjekken bare var strengt synkende; nå avvises duplikater (`id <= last`). Tre saker bruker referansetyper/SIMD (element-flagg 5 og `v128`) og er talt som «utenfor MVP», ikke som feil
- **Neste steg:** Utvide `.wast`-leseren med tekstformatet (WAT) slik at `assert_invalid`, `assert_return` og `assert_trap` med tekstmoduler også kjøres, og hente resten av `test/core` (aritmetikk, kontrollflyt, minne, konverteringer). WAT-leseren kan bygges videre på samme S-uttrykksparser: assembler moduler til binærformat med en egen liten koder (typer, funksjoner, minne, data), og kjør `invoke`-direktivene på tolken. Deretter 13: rapporten
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`; en seksjon kan bare forekomme én gang (custom unntatt).
- `core` mangler `floor`, `ceil`, `trunc`, `round_ties_even` og `sqrt` for `f32`/`f64` (de er `std`), så tolken har egne implementasjoner; `sqrt` er Newton med seks steg.
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.

<!-- SPDX-License-Identifier: Apache-2.0 -->
