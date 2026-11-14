STATUS: CONTINUE

- **Milepæl:** V2 Syntaks (V0 og V1 er ferdige og tagget `v0`, `v1`)
- **Oppgave:** V2 oppgave 8 (testkjører for `tests/parse/ok` og `tests/parse/err`, minst 150 tilfeller, ett per grammatikkregel), så 11 (spec §14 med kodeliste, STUBS), så rapport
- **Sist gjort:** V2 oppgave 1–7, 9, 10: diagnostikk, gjenoppretting, forslag, kommentarer, `varde fmt` (token-basert, D17, med sikkerhetsnett), `--norsk`/`--english`, `varde check`, fuzzing av gjenoppretting og fmt (2 mill. inndata rent). `just check` krever at `examples/` og `tests/run/` er formatert.
- **Neste steg:** lag `tests/parse/ok/*.varde` og `tests/parse/err/*.varde` (feil: første linje `// error: <melding>` og `// at: linje:kolonne`), og en testkjører `crates/varde-cli/tests/parse_cases.rs`. Test `every_grammar_rule_has_a_case`: hent produksjonsnavnene fra EBNF-blokkene i spec §3 og krev at hvert navn står i en `// rule:`-linje i minst ett tilfelle.
- **Blokkert:** ingenting

## Husk
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
