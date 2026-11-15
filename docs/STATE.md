STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 10 i `docs/milestones/v4.md` (closures), deretter resten av 9 (`map`, `filter`, `fold`, `flatMap`, `alle`, `Range`-verdier)
- **Sist gjort:** oppgave 9 nesten ferdig: lister (copy-on-write, indeks med felle, `leggTil`, `fjernSiste`, `sortert`, `nummerert`, `sammen`), ordbøker (par-liste i innsettingsrekkefølge), `for` over dem, tekstform for sammensatte verdier (D26), tekstmetoder, `Int("..")`/`Float("..")`, `as?` mellom heltall. Eksempel 05, 08, 12 og 22 kjører. Kjøretestene `collections` og `text_methods`.
- **Neste steg:** closures med fangede variabler (fanges som referanse, spec §6: variabelen legges i en boks når en closure fanger den), funksjonsverdier, kall via tabell. Så `map`/`filter`/`fold` m.fl. og `Range`-verdier.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
