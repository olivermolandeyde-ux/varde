STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 3 i `docs/milestones/v6.md`: offisiell `.wast`-leser og testkorpus i `tests/spec/`
- **Sist gjort:** Oppgave 10 er ferdig: `wasmi` er ute av `Cargo.toml`, `Cargo.lock`, testkoden og `docs/third-party.md`. Mocken, appene, tjenestene og kjøretestene bruker bare `varde-wasm`, og `docs/third-party.md` sier nå at repoet ikke har tredjepartsavhengigheter. Benchmarktallene fra oppgave 12 (26,04 ms mot 10,88 ms, 2,39x) er førte i journalen og skal i rapporten. Alle suiter er fortsatt grønne
- **Neste steg:** Oppgave 3: skriv en egen leser for `.wast` (`assert_return`, `assert_trap`, `assert_invalid`, `assert_malformed`, `assert_unlinkable`) og legg det offisielle korpuset i `tests/spec/`. Start med `assert_malformed` og `assert_invalid` (dekoder og validator), så `assert_return`/`assert_trap` (tolken). Kjente hindre: `.wast` bruker tekstformat (WAT) som må leses/assembleres for `assert_return`, og noen moduler importerer minne/globale/tabeller, som tolken avviser – de må enten støttes eller føres i `docs/STUBS.md` med begrunnelse. Deretter 13: rapport `docs/reports/v6.md` med karakterer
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
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.

<!-- SPDX-License-Identifier: Apache-2.0 -->
