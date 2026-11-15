STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 6 i `docs/milestones/v6.md`: felle-testene (deling på null, overflyt, utenfor minnet, `unreachable`, `call_indirect`-typefeil, stakkutømmelse). Deretter 8: `varde-host-mock` kjører `fn main`-programmer på vår motor
- **Sist gjort:** Tolken er ferdig (`crates/varde-wasm/src/interp.rs`, D38): verdi-stakk, egne kallrammer uten vertsrekursjon, kontrollrammer for `block`/`loop`/`if`, `br`/`br_if`/`br_table`/`return`, alle numeriske operasjoner 0x45–0xC4 og `trunc_sat`, konverteringer med felle, minne med vekst, `memory.copy`/`fill`, globale, tabell og `call_indirect`, `Host`-trait for importer, drivstoff og feller. Alle 49 kjøretester gir forventet logg på egen motor (`interp::every_run_test_matches_its_expected_log`). To feil ble funnet og rettet underveis: `return` hoppet bare ut av innerste blokk, og dekoderen spiste ikke de to reserverte null-bytene etter `memory.copy`/`memory.fill` (de ble tolket som `unreachable`) – begge har tester
- **Neste steg:** Utvide fellesuiten: felle utenfor minnet, heltallsoverflyt (`i32.div_s` med MIN/-1), `call_indirect` med feil type og stakkutømmelse, hver med en egen test som beviser felle og ikke `panic`; deretter koble mock-verten til `varde-wasm` slik at `just test` kjører kjøre- og lekkasjetestene på vår motor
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

<!-- SPDX-License-Identifier: Apache-2.0 -->
