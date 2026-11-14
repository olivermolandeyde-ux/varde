STATUS: CONTINUE

- **Milepæl:** V2 Syntaks (V0 og V1 er ferdige og tagget `v0`, `v1`)
- **Oppgave:** V2 oppgave 3 (feilgjenoppretting: `parse` gir tre + feilliste)
- **Sist gjort:** V2 oppgave 1–2: feilkatalog med koder og norsk tekst (`varde-syntax/src/messages.rs`), `Diagnostic::report` med kildelinje og markør, `--lang no` og `VARDE_LANG`. Fuzzeren krever at alle meldinger finnes i katalogen. Stack i debug løst med `opt-level = 1` (D16).
- **Neste steg:** gjenoppretting i `parser.rs`: samle feil i `Parser` i stedet for å returnere ved første; synkroniser på linjeskift/`}` i setninger og på deklarasjonsord i `file()`/`members()`. Maks 50 feil (E0126 finnes allerede i katalogen).
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
