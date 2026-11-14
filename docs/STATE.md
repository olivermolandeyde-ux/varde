STATUS: CONTINUE

- **Milepæl:** V2 Syntaks (V0 og V1 er ferdige og tagget `v0`, `v1`)
- **Oppgave:** V2 oppgave 1 (`Diagnostic` med kode, to språk, forslag og utskrift med kildelinje)
- **Sist gjort:** V1 ferdig: spec, full parser, 22 eksempler, kontrakt 0.2. Gjennomgangen ga fem treere; alle rettet (se `docs/reports/v1.md`).
- **Neste steg:** på gren `v2`, følg `docs/milestones/v2.md` fra oppgave 1. `Diagnostic` ligger i `crates/varde-syntax/src/lib.rs`; alle meldinger lages i dag som engelske strenger i `lexer.rs`, `parser.rs` og `vapi.rs`.
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
