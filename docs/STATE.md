STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 8 i `docs/milestones/v4.md` (enums, `match`, Optional); deretter siste rest av 7
- **Sist gjort:** oppgave 7 nesten ferdig: structs med copy-on-write, klasser, metoder (`self` lånes, `mut fn` gir `self` tilbake), konstruktører med standardverdier, typekonstanter, `weak`-felt (svak celle), `Float.sqrt` m.fl. Kjøretestene `structs` og `classes`, lekkasjetestene `leaks.rs` (sterk sykel lekker 2, `weak` gir 0).
- **Neste steg:** Optional (`if let`, `??`, `!`, `?.`, `== nil`), enums med data og `match`. Når Optional virker: test at et `weak`-felt leses som `nil` etter at objektet er borte, og kryss av oppgave 7.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
