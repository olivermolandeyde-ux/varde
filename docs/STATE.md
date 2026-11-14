STATUS: CONTINUE

- **Milepæl:** V2 Syntaks (V0 og V1 er ferdige og tagget `v0`, `v1`)
- **Oppgave:** V2 oppgave 5 (lexeren bevarer kommentarer), så 6 (`varde fmt`)
- **Sist gjort:** V2 oppgave 1–4: feilkatalog, norsk/engelsk, gjenoppretting, og forslag til retting (feilstavet og norsk nøkkelord, `=` i betingelse, manglende `)`/`]`/`}`/`"`/`,`/`;`). Hvert forslag testes ved å bruke det og parse på nytt.
- **Neste steg:** la `Lexed` få en liste `comments: Vec<(Span, String)>` (linje- og blokkommentarer, også `///`), uten å endre tokens. Så en ny modul `varde-syntax/src/fmt.rs` som skriver ut AST-et og fletter inn kommentarene etter posisjon.
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
