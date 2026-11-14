STATUS: CONTINUE

- **Milepæl:** V3 Typer (V0, V1, V2 er ferdige og tagget)
- **Oppgave:** lag `docs/milestones/v3.md`, deretter første oppgave der
- **Sist gjort:** V2 ferdig og tagget `v2`. Gjennomgangen ga én treer (forslag til retting) og fire firere; alt rettet med tester (se `docs/reports/v2.md`).
- **Neste steg:** gren `v3`. V3 krever navneoppslag, typeinferens, generics, Optional, Result, enum + `match` med dekningssjekk, capability-sjekk og sjekk mot blokkering i UI-kode, med 200+ tester (gyldige og ugyldige), inkludert «fil uten håndtak gir feil». Typesjekken i `varde-types` er i dag bare V0-delsettet og må skrives på nytt. Ta inn mutasjonsfuzzing av eksemplene (se `docs/reports/v2.md`).
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
