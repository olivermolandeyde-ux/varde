STATUS: CONTINUE

- **Milepæl:** V4 Kodegenerering (V0–V3 er ferdige og tagget)
- **Oppgave:** 7 i `docs/milestones/v4.md` (structs, klasser, `weak`, metoder)
- **Sist gjort:** V4 oppgave 1–6: IR, koder, runtime i modulen, lavering fase 1 (`crates/varde-ir/src/lower.rs`). V0-koden er fjernet. 8 kjøretester (alle sjekker 0 levende objekter etter `main`) og felletester for overflyt, deling og skift.
- **Neste steg:** structs og klasser (blokker med felt, copy-on-write, `weak`), metoder med `self`, så enums/`match`/Optional (oppgave 8). Ting som ikke er lavert ennå gir E0294; listen i `crates/varde-cli/tests/lowering.rs` skal krympe.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.

<!-- SPDX-License-Identifier: Apache-2.0 -->
