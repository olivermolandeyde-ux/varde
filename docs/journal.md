# Journal

## 2026-11-14 – V0 Grunnmur
- Repo opprettet, masterprompten lagret ordrett som `AGENTS.md`.
- Verktøy funnet på maskinen: cargo/rustc 1.99.1, just 1.58.0, rustup 1.29.1, bare-metal-målene er installert. Ingenting måtte installeres.
- Workspace med sju krates. Delsett: `fn`, kall uten argumenter, `print("...")`, `//`-kommentarer.
- `wasmi` 2.0.0 valgt som testverktøy (D1). Egen deterministisk fuzzer i stedet for cargo-fuzz (D2).
- Benchmark fant en ekte feil: strenger ble internert med lineært søk, 100 000 linjer tok 2,66 s. Byttet til `HashMap`, nå 40 ms.
- `just ci` grønn. V0 tagget.
- Fersk underagent satte karakterer: 3 på mock-verten (4 GiB-allokering før grensesjekk) og 3 på docs (karakterer og tagg manglet). Begge rettet, nye tester lagt til. Rapporten viser både opprinnelig karakter og rettingen.
