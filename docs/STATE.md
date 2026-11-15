STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** V4-rapport: skriv `docs/reports/v4.md`, få karakter fra en fersk underagent som kjører testene selv, rett alt under 4, slå sammen til main, tag `v4`
- **Sist gjort:** oppgave 14–15: alle 15 eksempler med `main` gir riktig utdata uten lekkasjer; 42 kjøretester; codegen-fuzz (med og uten optimalisering, sammenlignet) fant seks feil, alle rettet med tester; benchmark med hele kjeden: 100 000 linjer variert kode kompilert på ~0,6 s og kjørt. Lokale variabler gjenbrukes nå (stor `main` overskred grensen for antall lokale).
- **Neste steg:** rapport og vurdering.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
