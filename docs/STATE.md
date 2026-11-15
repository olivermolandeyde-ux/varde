STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 3 i `docs/milestones/v6.md`: offisiell `.wast`-leser og testkorpus i `tests/spec/`
- **Sist gjort:** Kraten `varde-wasm` er opprettet (`no_std` + `alloc`, ingen avhengigheter) med dekoder for hele binærformatet: alle seksjoner, alle MVP-instruksjoner, fortegnsutvidelse, bulk-minne, LEB128 og feil med byte-posisjon. Fem tester: hello world, alle kjøretestene, alle hovedeksemplene, ødelagte moduler, og 20 000 muterte + 20 000 tilfeldige inndata uten krasj. Bygger for `x86_64-unknown-none` og `aarch64-unknown-none` (`just nostd`).
- **Neste steg:** Task 3: legg den offisielle `.wast`-korpusen i `tests/spec/`, skriv vår egen leser for `.wast`/assertions (D40), og la `assert_malformed`/`assert_invalid` kjøre først. Deretter validator (task 4) og tolk (task 5). Kjente hull: `varde-wasm` dekoder bare MVP-pluss sign-extension og bulk-minne (ingen referansetyper, SIMD eller multi-memory); det er med vilje og står i milepælen.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som kostet en runde i V6: versjonsfeltet er fire rå byte (ikke LEB128), og hver del-leser må bære en absolutt base-offset, ellers peker alle feil på byte 0.

<!-- SPDX-License-Identifier: Apache-2.0 -->
