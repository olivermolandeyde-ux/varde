STATUS: CONTINUE

- **Milepæl:** V1 Spesifikasjon (V0 er ferdig og tagget `v0`)
- **Oppgave:** V1 oppgave 1 (`docs/spec.md`: leksikalsk struktur og grammatikk)
- **Sist gjort:** V0 ferdig: hele kjeden fra `.varde` til kjørt WASM for et lite delsett, `just ci` grønn, rapport i `docs/reports/v0.md`
- **Neste steg:** skriv `docs/spec.md` på gren `v1` (planen står i `docs/milestones/v1.md`); språkvalgene er oppsummert i `docs/decisions.md` D7–D12
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
