<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Rapport: V11-ytelse

Plan: `docs/milestones/v11-ytelse.md`. Tall og forklaringer: `docs/reports/perf-baseline.md` (måling underveis) og `docs/reports/full-benchmark.md` (full benchmark, 14. des 2026, commit `8bdceeb`). Beslutninger: D142–D154.

## Hva ble gjort
- Målerigg og korpus: ti Varde-programmer med Rust-motstykke og fem WAT-kjerner (`just perf`), instruksjonstelling som stabilt måltall (`just perf-count`, `docs/reports/perf-instr.txt`).
- Kodegenerering for x86-64: resultatregister, deling av løkkevariabler, hopptråding, felles grensesjekker, selvinlining, magiske tall for divisjon, typet minne i `cse`.
- Kjøretid (speilet i Rust og Varde): tekst utvides på stedet, hash-indeks for ordbøker, kompakte `Bool`-tabeller.
- ARM64: kjørt for første gang (qemu og GitHub-jobb); en ekte feil i `memory.copy`/`memory.fill` ble funnet og rettet (D154).

## Resultat (x86-64, forhold mot vanlig Rust, median av fem kjøringer)
bintrees 0,96; dispatch 1,04; mandelbrot 1,40; strings 1,42; fib 1,51; dict 1,78; collatz 1,86; primes 2,39; spectral 2,56; nbody 3,15. Målet (alle innen 1,5×) er ikke nådd for fire programmer. Tiden på maskinen svinger ±30 %.

## Karakterer
- Fersk underagent, runde 1 og 2 (HEAD `17c1e3f`): korrekthet 4, ærlighet 4, ytelse 3, ingeniørkvalitet 4, helhet 4.
- Ekstern vurderer (benchmarkrapporten, meldt av Oliver): bestått, 5, med lekse til senere. Selve vurderingen står ikke i repoet.

## Restliste
Se «Restliste» i `docs/milestones/v11-ytelse.md`.
