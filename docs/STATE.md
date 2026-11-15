STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 6 i `docs/milestones/v6.md`: felle-testene (overflyt, utenfor minnet, `unreachable`, `call_indirect`-typefeil, stakkutømmelse). Deretter 9: apper og tjenester på vår motor
- **Sist gjort:** `varde-host-mock` kjører nå `fn main`-programmer på `varde-wasm` (oppgave 8): `run`, `run_with_fuel` og `run_logged` laster og validerer modulen, kaller `main` og deretter `varde_live` med en `MainHost` som bare gir `log_write` – med samme feiltekster som før («handle 2 is not a log handle», «outside memory», «invalid module», «trap»). Under dette fant testene en validatorfeil: kode etter `return` er utilgjengelig, men `pop` godtok bare `i32` der, så `br` som trengte `i64` ble avvist i optimalisert kode. `pop` tar nå imot forventet type når rammen er utilgjengelig, med regresjonstest. Alle kjøre-, lekkasje-, felle-, verts- og optimaliseringstestene går på egen motor
- **Neste steg:** Utvide fellesuiten (oppgave 6) med én test per felle: heltallsoverflyt, utenfor minnet, `unreachable`, `call_indirect` med feil type og stakkutømmelse; deretter oppgave 9: flytt `host.rs` (UI, filer, klokke, Gates) fra `wasmi` til `varde-wasm`, slik at app- og tjenestetestene også går på egen motor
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
