STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 9 i `docs/milestones/v6.md`: apper og tjenester på `varde-wasm` (`host.rs`: UI, filer, klokke, nett, Gates, supervisjon)
- **Sist gjort:** Fellesuiten er komplett (oppgave 6): `crates/varde-wasm/tests/traps.rs` beviser at hver kjørefeil er en felle og ikke `panic` – lesing utenfor minnet, deling på null, `MIN / -1`, `unreachable`, `call_indirect` med feil type, null element, indeks utenfor tabellen og stakkutømmelse. Den delte testbyggeren ligger i `tests/common/mod.rs`. Kjøre-, lekkasje-, felle-, verts- og optimaliseringstestene går allerede på egen motor via `varde-host-mock` (oppgave 8)
- **Neste steg:** Oppgave 9: la `crates/varde-host-mock/src/host.rs` bruke `Instance`/`Host` fra `varde-wasm` i stedet for `wasmi` (UI-treet, filer i midlertidig mappe, klokke, nett, Gates, oppgavekø og automatisk omstart), slik at app-, async-, tjeneste- og vertsgrensetestene også går på vår motor. Deretter 10 (fjern `wasmi`), 11 (fuzz), 12 (benchmark) og 13 (rapport); oppgave 3 (det offisielle `.wast`-korpuset) tas når vertskoblingen er ferdig
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`.
- `core` mangler `floor`, `ceil`, `trunc`, `round_ties_even` og `sqrt` for `f32`/`f64` (de er `std`), så tolken har egne implementasjoner; `sqrt` er Newton med seks steg.
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.

<!-- SPDX-License-Identifier: Apache-2.0 -->
