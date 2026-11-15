STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 10 i `docs/milestones/v6.md`: fjern `wasmi` fra `varde-host-mock`, `varde-cli` (dev), `Cargo.lock` og `docs/third-party.md`
- **Sist gjort:** Oppgave 9 er ferdig: hele app- og tjenesteverten (`host.rs`, 23 vertsfunksjoner fra kontrakt 0.3) kjører på `varde-wasm`. `State` implementerer `Host` med `dispatch` på funksjonsnavn, `Ctx { state, mem }` og de gamle feiltekstene; `App` eier `Instance` og kaller `start`, `ui_event`, `alloc`, `resume`, `gate_message` og `varde_live` gjennom `Instance::invoke`. En feil underveis: `advance_services` tok `World` ut av tjenestens `State` mens den kjørte, så `gate_reply` havnet i en tom verden og tjenesten krasjet; nå har `advance` og `advance_own` hvert sitt ansvar. Grønne suiter: `ui` (4), `host_examples` (8), `capabilities` (4), `services` (6), `blocking` (5), `run_tests` (4), `leaks` (3), `traps` (4), `optimize` (1), `runtime` (5), `host` (6), `cli` (2), `examples` (10)
- **Neste steg:** Oppgave 10: mockens `Cargo.toml` mister `wasmi`, `varde-cli`s dev-avhengighet forsvinner sammen med `bench::engine_against_wasmi` (tallene 26,04 ms mot 10,88 ms er ført i journalen og skal i rapporten), og `docs/third-party.md` oppdateres. Deretter 3 (offisielt `.wast`-korpus) og 13 (rapport)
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
