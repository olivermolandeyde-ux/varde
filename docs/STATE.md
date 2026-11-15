STATUS: CONTINUE

- **Milepæl:** V6 WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** lag `docs/milestones/v6.md` fra roadmap i `AGENTS.md`, deretter første oppgave der
- **Sist gjort:** V5 ferdig og tagget `v5`: kontrakt 0.3 er låst og implementert i mock-verten; apper tegner UI-treet, `async`/`await` suspenderer ekte, tjenester tar meldinger med supervisjon, og blokkerende kall (`sov`, `lesAltNå`) virker i tjenester. 170 tester, fuzz, benchmarks og `just ci` grønne (`docs/reports/v5.md`). Underveis fant fuzzeren at `weak` på et tall-felt ga ugyldig WASM; det er nå en typesjekkfeil (E1131) med test.
- **Neste steg:** gren `v6`. Les roadmapen for V6: egen WASM-motor (`varde-wasm`, `no_std`): dekoder, validator og tolk, som skal kjøre de offisielle WASM-spesifikasjonstestene og overta for `wasmi` i testene. Kjente hull å ta med: avbrytelse av oppgaver (først når egen kjøretid finnes, D35), media-koblingen (`api/media.vapi`), og `wasmi`-avhengigheten i `varde-host-mock`.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.

<!-- SPDX-License-Identifier: Apache-2.0 -->
