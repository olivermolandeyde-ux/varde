STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** lag `docs/milestones/v4.md`, deretter første oppgave der
- **Sist gjort:** V3 ferdig og tagget `v3`: typesjekken for hele språket. To gjennomganger; alle hull i mål 1 og 3 rettet med tester (se `docs/reports/v3.md`).
- **Neste steg:** gren `v4`. V4: mellomrepresentasjon fra det typesjekkede treet (typetabellen `Checked.types` gir typen til hvert uttrykk), optimaliseringer (konstantfolding, inlining, død kode), WASM-utdata, runtime med referansetelling og UTF-8-strenger i `varde-rt`. Mål: alle eksempler kjører med forventet utdata, ingen minnelekkasje. Erstatt V0-porten (`varde_types::check`) og `varde-ir` sitt V0-format.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
