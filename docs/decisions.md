# Beslutninger

## D1 – WASM-runtime som testverktøy i V0–V5
Alternativer: (a) `wasmi` som Rust-avhengighet, (b) `wasmtime` som Rust-avhengighet, (c) Node.js som ligger på maskinen, (d) skrive egen tolk allerede nå.
Valg: **(a) `wasmi` 2.0.0**. Ren Rust-tolk, liten, rask å bygge, og vertsfunksjonene kan skrives i Rust i `varde-host-mock`. (b) er mye tyngre å bygge. (c) krever JS-lim og et ekstra verktøy. (d) er V6 sin jobb. `wasmi` fjernes når `varde-wasm` tar over i V6.

## D2 – Fuzzing uten cargo-fuzz
Alternativer: (a) `cargo-fuzz`/libFuzzer, (b) egen deterministisk fuzzer som vanlig test, (c) `proptest`.
Valg: **(b)**. (a) krever nightly-kompilator og installasjon, som bryter låst verktøykjede og «ikke installer uoppfordret». (c) er en ny avhengighet for noe 60 linjer løser. Fuzzeren har fast frø, tre strategier (rå bytes, token-suppe, muterte gyldige programmer) og sjekker to ting: kompilatoren krasjer aldri, og alt den godtar er en gyldig modul. Svakhet: ikke dekningsstyrt. Vurderes på nytt i V2 og V6.

## D3 – `print` og standardloggen
Alternativer: (a) `print` uten håndtak, (b) `print` skriver til et standard logg-håndtak (nr. 1) som alle apper får ved start, (c) ingen `print`, kun `logg.skriv(...)` med eksplisitt håndtak.
Valg: **(b)**. Kontrakten sier at alt går via håndtak, så (a) er ute. (c) gjør hello world tungvint. Verten sjekker håndtaket, så regelen håndheves også under kompilatoren.

## D4 – Arkitekturen vi ikke kjører på (gjelder V7)
Maskinen er ARM64 macOS, og `qemu-user` finnes ikke på macOS. Avgjøres i V7. Kandidater: x86-64-kode kjørt via Rosetta 2, eller `qemu-system-x86_64` (finnes på maskinen) med en minimal testkjerne. Testen skal ikke svekkes.

## D5 – Verktøykjede
Låst til Rust 1.99.1, samme som `tindr-os`, slik at krates som flyttes dit bygger likt.

## D6 – Hvor SPDX-linja står
Alle kildefiler og konfigurasjonsfiler (`.rs`, `.toml`, `.varde`, `.vapi`, `justfile`) har SPDX-linje. Unntak: Markdown (første linje i `STATE.md` er låst av loopen, og `AGENTS.md` skal være ordrett), fasitfiler (`.expected`, innholdet er testdata) og `Cargo.lock` (generert). Repoet som helhet er Apache-2.0 via `LICENSE`.
