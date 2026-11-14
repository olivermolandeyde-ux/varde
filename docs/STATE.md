STATUS: CONTINUE

- **Milepæl:** V3 Typer (V0, V1, V2 er ferdige og tagget)
- **Oppgave:** V3 oppgave 14 (testtilfeller for typesjekken, 200+), og ytelse: hver sjekk bygger standardbiblioteket på nytt (fuzz 20 s → 190 s)
- **Sist gjort:** Første versjon av typesjekken (`varde-types`: `ty.rs`, `env.rs`, `body.rs`, `expr.rs`, `exhaust.rs`, `check.rs`) og standardbiblioteket i `std/*.varde`. Koblet inn i `compile` og `varde check`. Alle eksempler unntatt 18 (moduler fra andre pakker, V8) sjekkes uten feil. Typefeil har koder E1000–E1106 med norsk tekst.
- **Neste steg:** (1) `tests/check/ok` og `tests/check/err` med 200+ tilfeller, særlig ugyldige programmer som beviser at sjekken faktisk stopper feil; (2) akseptansetestene i `docs/milestones/v3.md`; (3) bygg standardbiblioteket én gang og gjenbruk det; (4) protokollkrav (en type som sier den følger en protokoll, må ha metodene).
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
