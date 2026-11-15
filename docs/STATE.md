STATUS: CONTINUE

- **Milepæl:** V5 Vertskontrakt (V0–V4 er ferdige og tagget)
- **Oppgave:** lag `docs/milestones/v5.md` fra roadmap i `AGENTS.md`, deretter første oppgave der
- **Sist gjort:** V4 ferdig og tagget `v4`: hele språket utenom async/apper/tjenester/UI kompileres til WASM, 15 eksempler og 48 kjøretester gir riktig utdata uten lekkasjer, optimaliseringer, codegen-fuzz og benchmark (100 000 linjer på ~0,6 s). To uavhengige gjennomganger; alt de fant er rettet med tester (`docs/reports/v4.md`).
- **Neste steg:** gren `v5`. Les roadmapen for V5 i `AGENTS.md`. Kjente hull fra V4 som hører hjemme her: `async`/`await`, apper, tjenester, UI og handles går fortsatt til E0294; `comptime` regnes ut der den brukes; mock-verten har bare logg.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
