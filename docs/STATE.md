STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 14–15 i `docs/milestones/v4.md`: ≥40 kjøretester, `examples::all_main_examples_run`, codegen-fuzz, benchmark med hele kjeden; så rapport og karakter
- **Sist gjort:** oppgave 13: `varde-ir/src/opt.rs` (konstantfolding som aldri fjerner en felle, utflating av blokker og død kode, inlining av funksjoner med én bruker eller svært små, fjerning av ubrukte funksjoner). Akseptansetester `optimize::*`; alle kjøretester gir samme utdata med og uten optimalisering, og modulene blir mindre. Rettet: tellere i `for` over tekst/lister ble ikke nullstilt i en ytre løkke.
- **Neste steg:** flere kjøretester (mål ≥40), test som kjører alle 15 eksempler med forventet utdata, fuzz som kjører generert kode, benchmark.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
