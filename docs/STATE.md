STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 11 i `docs/milestones/v4.md` (generics, protokoller, `extend`), så 12 (`throws`/`try`/`catch`, `comptime`)
- **Sist gjort:** oppgave 9 og 10: `map`/`filter`/`fold`/`flatMap`/`alle`, `Range`-verdier, closures som fanger `var` gjennom en celle (delt med omgivelsen), funksjonsverdier, kall via tabell. Eksempel 04 og 11 kjører. Kjøretesten `closures`.
- **Neste steg:** protokollverdier (boks med typenummer, fordeler per metode), `is`/`as?` på dem, `extend` med metoder, generiske typer (monomorfisering virker alt for funksjoner; sjekk structs/klasser med typeparametre). Så feil (`throws`).
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
