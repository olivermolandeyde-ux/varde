STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 9 i `docs/milestones/v4.md` (lister, ordbøker, områder, `@builtin`-funksjoner)
- **Sist gjort:** oppgave 7 og 8: structs/klasser/`weak`, enums med og uten data, `match` med alle mønstre (unntatt `is`), tupler, Optional (`if let`, `guard let`, `while let`, `??`, `!`, `?.`, `== nil`, smart cast). Kjøretestene `optionals` og `enums`; `weak` leses som nil når objektet er borte.
- **Neste steg:** lister (`[T]`, indeksering med felle, `leggTil`, `antall`, `for`), ordbøker, `Range`-verdier, så resten av `@builtin`-funksjonene i `std/`. Da kjører eksempel 05, 08 og 12.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
