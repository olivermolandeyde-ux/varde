STATUS: CONTINUE

- **Milepæl:** V1 Spesifikasjon (V0 er ferdig og tagget `v0`)
- **Oppgave:** V1 oppgave 10 (`docs/tindr-api.md` 0.2, `api/*.vapi`, `.vapi`-parser med fuzzing), så 12 (FOR-TINDR), rapport og tagg
- **Sist gjort:** V1 oppgave 1–9 og 11: `docs/spec.md`, full parser i `varde-syntax`, 22 eksempler som parses, fuzzer og benchmark utvidet. `just ci` grønn.
- **Neste steg:** lag kraten `varde-vapi` (parser for `.vapi`), skriv `api/*.vapi` for logg, tid, filer, nett, UI og Gates, test `vapi::all_api_files_parse`, fuzz den
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
