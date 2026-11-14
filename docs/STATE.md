STATUS: CONTINUE

- **Milepæl:** V2 Syntaks (V0 og V1 er ferdige og tagget `v0`, `v1`)
- **Oppgave:** lag `docs/milestones/v2.md`, deretter første oppgave der
- **Sist gjort:** V1 ferdig: spec, full parser, 22 eksempler, kontrakt 0.2. Gjennomgangen ga fem treere; alle rettet (se `docs/reports/v1.md`).
- **Neste steg:** gren `v2`. V2 krever: feilgjenoppretting i parseren (flere feil per fil), `varde fmt` (idempotent), feilmeldinger på norsk og engelsk med forslag, 150+ parsertester. Parseren og AST-et finnes; `fmt` trenger kommentarer bevart (lexeren kaster dem i dag).
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
