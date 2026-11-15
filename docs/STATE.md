STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 9 i `docs/milestones/v6.md`: apper og tjenester på `varde-wasm` (`host.rs`: UI, filer, klokke, nett, Gates, supervisjon)
- **Sist gjort:** Fuzz (oppgave 11) og benchmark (oppgave 12) er ferdige. Fuzzeren kjører 10 programmer × 300 mutanter (bitflipp, bytebytte, trunkering) gjennom dekoder, validator og tolk med 200 000 drivstoff: ingen panikk, og mutanter som validerer kjøres. Benchmarken sammenligner først logg og lekkasjetall mot `wasmi` på alle 49 kjøretester (helt like), og måler så samme arbeid på begge sider: **26,04 ms for varde-wasm mot 10,88 ms for wasmi (2,39x)**, 49 programmer × 3 runder i release på denne maskinen
- **Neste steg:** Oppgave 9. `App` skal eie `Instance`; siden `Instance` låner modulbyttene, lar mocken dem ligge i minnet med `Box::leak` (bare testverten, dokumentert i `docs/STUBS.md`). Deretter skrives de 23 vertsfunksjonene om fra `wasmi`-closures til `Host::call` med `match` på navn, `Ctx { state, mem }` og de eksisterende hjelperne; `App`-metodene (`start`, `fire`, `answer`, `settle`, `deliver_request`, `live`) bruker `Instance::invoke`. Etterpå 10: fjern `wasmi` fra `varde-host-mock`, `varde-cli` (dev) og `docs/third-party.md`, og 13: rapporten med tallene over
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

<!-- SPDX-License-Identifier: Apache-2.0 -->
