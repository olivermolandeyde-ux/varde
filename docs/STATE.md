STATUS: CONTINUE

- **Milepæl:** V2 Syntaks (V0 og V1 er ferdige og tagget `v0`, `v1`)
- **Oppgave:** V2 oppgave 4 (forslag til retting for de fem feiltypene)
- **Sist gjort:** V2 oppgave 1–3: feilkatalog, norsk/engelsk utskrift, og feilgjenoppretting (`parse_all` gir tre + alle feil, maks 50). Lexeren lager `TokenKind::Error`/`ExprKind::Error` som plassholder så én feil gir én melding.
- **Neste steg:** forslag (`Diagnostic::suggest`) for: feilstavet nøkkelord (E0123), norsk nøkkelord uten `#språk norsk` (E0122), `=` i betingelse (E0124), manglende `)`/`}`/`"` (E0125 eller innsetting), og `;` mellom setninger. Manglende `}` på slutten har allerede forslag.
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
