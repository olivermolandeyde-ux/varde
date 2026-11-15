STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 13 i `docs/milestones/v4.md` (optimaliseringer: konstantfolding, inlining, død kode), så 14–15 (≥40 kjøretester, alle 15 eksempler, lekkasjer, fuzz, benchmark)
- **Sist gjort:** oppgave 12: feilregister (D27), `throw`/`try`/`try?`/`try!`/`do`-`catch` med mønstre, tekstform for protokollverdier, typer som verdier (`felter(Bruker)`). Typesjekken slår nå opp typen i `catch Type.case`. Eksempel 09, 19 og 20 kjører; alle 15 eksempler med `main` kjører nå. Kjøretestene `errors` og `comptime_values`.
- **Neste steg:** optimaliseringspass på IR (folding, inlining av små funksjoner, fjerne død kode) med tester `optimize::*`; så kjøretester opp til ≥40, `examples::all_main_examples_run`, codegen-fuzz og benchmark.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
