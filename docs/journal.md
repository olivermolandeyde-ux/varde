# Journal

## 2026-11-14 – V0 Grunnmur
- Repo opprettet, masterprompten lagret ordrett som `AGENTS.md`.
- Verktøy funnet på maskinen: cargo/rustc 1.99.1, just 1.58.0, rustup 1.29.1, bare-metal-målene er installert. Ingenting måtte installeres.
- Workspace med sju krates. Delsett: `fn`, kall uten argumenter, `print("...")`, `//`-kommentarer.
- `wasmi` 2.0.0 valgt som testverktøy (D1). Egen deterministisk fuzzer i stedet for cargo-fuzz (D2).
- Benchmark fant en ekte feil: strenger ble internert med lineært søk, 100 000 linjer tok 2,66 s. Byttet til `HashMap`, nå 40 ms.
- `just ci` grønn. V0 tagget.
- Fersk underagent satte karakterer: 3 på mock-verten (4 GiB-allokering før grensesjekk) og 3 på docs (karakterer og tagg manglet). Begge rettet, nye tester lagt til. Rapporten viser både opprinnelig karakter og rettingen.

## 2026-11-14 – V1 Spesifikasjon (del 1)
- Språkvalg D7–D12 skrevet før spec. `docs/spec.md` dekker alle delene milepælen krever.
- `varde-syntax` skrevet om: ny lexer (interpolasjon, tall, nøstede kommentarer, norsk modus), fullt AST, parser for hele grammatikken. Typesjekk og IR godtar fortsatt bare V0-delsettet og sier «cannot generate code for it yet» for resten.
- Funn underveis: (1) en linje som starter med `.` i en `match`-arm uten krøllparenteser må starte neste arm, ellers leses `.rektangel(...)` som medlemsoppslag på forrige arm. Lagt inn som regel i spec. (2) Dybdegrense 256 ga stack overflow i debug-bygg på testtråder (2 MB). Satt til 100 i parser og spec. (3) `Stabel<Int>()` i uttrykk er ikke lov (typeargumenter utledes); eksempelet ble rettet og regelen skrevet inn.
- V0-testene som hadde to setninger på én linje uten `;` fikk `;` (ny grammatikk krever skille). Ingen test er fjernet.
- 22 eksempler parses. Benchmark: 100 317 linjer fullt språk parses på 79 ms.
