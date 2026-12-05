<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Rapport V10.0 – analyse av full selvhosting

Denne rapporten er en analyse, ikke en ferdig milepæl. Den erklærer ikke self-hosting. V9-taggen er urørt, og ingen kompilatorlogikk er flyttet til Varde.

## Funn

1. **All kompilatorlogikk er Rust.** Frontend, typesjekk, IR, kodegenerering og driver er ca. **28 200 linjer Rust**. Varde-koden i repoet er standardbiblioteket (316 linjer) og eksemplene; ingen av dem er en kompilator.
2. **V9-ABI-en er Rust-spesifikk.** `crates/varde-selfhost` er en Rust-`cdylib` med minne-ABI. Varde-språket kan ikke eksportere en slik funksjon; `main`, `app` og `tjeneste` er de eneste enhetene.
3. **Binær I/O mangler i Varde.** Kontrakten skriver bytes, men `File.skriv` tar `String`. En WASM-modul er vilkårlige bytes, så en Varde-kompilator kan ikke skrive resultatet uten et byte-API.
4. **Flerfilspakker mangler.** `import` fra en annen pakke kompileres ikke, og pakkegrafen fra D65 er ikke implementert. En kompilator på 15 000+ linjer bør ikke være én fil.
5. **Symboltabeller er lineære.** Ordbøker er lister av par, og sortering er O(n²). Det er en reell ytelsesrisiko for typesjekk og kodegenerering.
6. **Determinisme må designes inn.** Kodegenerering og symbolrekkefølge må være helt deterministiske for at stage2 og stage3 skal bli byte-identiske.

## Plan

V10 er delt i V10.1–V10.8: fundament (byte-I/O, kompilator-ABI, flerfilspakker, harness), lexer, parser, typesjekk, kjerne-backend, fullt språk, selvkompilering og herding. Detaljene, avhengighetene og verifikasjonsmatrisen står i `docs/analysis/v10-selfhost.md`; milepælen står i `docs/milestones/v10.md`.

## Hva som er bevist nå

- At den Rust-bygde kompilatoren kjører på `varde-wasm` (V9-testene).
- At hele eksempelkorpuset gir byte-identisk utdata fra den Rust-bygde WASM-modulen (V9).

## Hva som ikke er bevist

- At noen del av kompilatoren kan skrives i Varde og kompilere seg selv.
- At stage2 og stage3 kan bli byte-identiske.
- At ytelse, rekursjon og minne holder for en kompilator på tolken.

## Karakter for V10.0

| Oppgave | Karakter | Grunn |
|---|---|---|
| Arkitekturkartlegging | 5 | Alle kratene, LOC, inngangspunkter og ABI-er kartlagt |
| Mangelsanalyse | 5 | Seks konkrete blokkere med løsning og milepæl |
| Bootstrap-design | 5 | Stage0–stage3, fixed point, uavhengighet og ren checkout |
| Oppdeling og verifikasjon | 5 | Åtte delmilepæler med avhengigheter og testmatrise |
| Implementering | 1 | Ikke startet, som krevd i V10-oppdraget |

V10 som helhet er ikke vurdert; den kan ikke vurderes før V10.1–V10.8 er levert.
