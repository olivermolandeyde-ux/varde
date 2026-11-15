STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 12 i `docs/milestones/v4.md` (`throws`/`try`/`catch`, `comptime`, konstanter)
- **Sist gjort:** oppgave 11: protokollmetoder sendes statisk når typen er kjent (standardmetoder lages per type), protokollverdier er en boks med typenummer, og en fordeler per metode bygges når alle typene er kjent. `is`/`as?`/`is`-mønster på protokollverdier. Generiske typer og funksjoner monomorfiseres. Eksempel 10 og 21 kjører. Kjøretesten `protocols`.
- **Neste steg:** feil: et globalt feilregister (spec-design i v4.md), `throw`, `try`, `try?`, `try!`, `do/catch`. Så eksempel 09, 19 (comptime), 20 (norsk). `mut fn` på protokollverdi gir fortsatt E0294.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
