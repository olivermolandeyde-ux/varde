<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Utvikling av Varde

Denne siden er for dem som endrer kompilatoren, motoren eller vertskontrakten.
Språket selv beskrives i `docs/guide-no.md` og `docs/spec.md`.

## Oppbygning

| Sti | Hva det er |
|---|---|
| `crates/varde-syntax` | lexer, parser, AST, formatering, feilkatalog, `.vapi`-leser |
| `crates/varde-types` | navneoppslag, typeinferens, capability- og blokkeringssjekk |
| `crates/varde-ir` | lavering til en WASM-formet IR, kjøretidshjelpere, optimaliseringer |
| `crates/varde-wasmgen` | IR → WebAssembly-bytes |
| `crates/varde-wasm` | vår egen dekoder, validator og tolk (`no_std` + `alloc`) |
| `crates/varde-aot` | WASM → x86-64/ARM64 (`no_std` + `alloc`) |
| `crates/varde-rt` | kontraktskonstanter og kjøretidslayoutet Tindr er avhengig av |
| `crates/varde-host-mock` | deterministisk vert: tekst-UI, midlertidige filer, falskt nett, tjenester |
| `crates/varde-cli` | `varde build/run/check/fmt/pkg/lsp`, JSON, pakker |
| `crates/varde-selfhost` | kompilatoren bygget for `wasm32-wasip1`, med et minne-ABI |
| `std/` | standardbiblioteket, skrevet i Varde |
| `api/*.vapi` | vertsfunksjoner en Varde-app kan kalle (kontrakten) |
| `examples/` | kjørbare eksempler, hvert med en håndskrevet `.expected` |
| `tests/` | parser-/typesjekktilfeller, `.wast`-korpuset, kjøreprogrammer |
| `templates/app/` | app-malen |

## Kommandoer

```sh
just check   # fmt, clippy -D warnings, bygg, alle raske tester
just test    # check + bare-metal-bygg (no_std)
just ci      # test + fuzz-røyktest + benchmarks + langsomme tester + selfhost
just fuzz    # lengre mutasjonskjøring (release)
just bench   # kompilator- og AOT-benchmark mot Rust
just slow    # tester som er for langsomme for hver kjøring
just selfhost
```

Alle testkommandoer har timeout. `just ci` tar flere minutter; kjør den i
bakgrunnen og les loggen.

`just nostd` bygger `varde-rt`, `varde-wasm` og `varde-aot` for
`x86_64-unknown-none` og `aarch64-unknown-none`. De kratene går inn i Tindr og
skal ikke bruke `std` eller tredjepart. Varde har ingen tredjepartsavhengigheter;
`docs/third-party.md` fører spec-korpuset som data.

## Vertskontrakten

`docs/tindr-api.md` og `api/*.vapi` beskriver alle vertsfunksjoner. Et
vertshåndtak er en capability: kode uten håndtaket kompilerer ikke. Kontrakten
har versjon (`varde_rt::CONTRACT_VERSION`); hver endring får ny versjon og en
linje i `docs/FOR-TINDR.md` med hva OS-agenten må gjøre. Mock-verten
implementerer kontrakten for testene og er referansen for Tindr.

Hot reload krever samme datalayout, globale typer, importsignaturer og
funksjonsformer; `App::reload` avviser en modul som ikke passer. Callback-ID-er
bærer et 32-bit bildenummer (kontrakt 0.8), så en gammel hendelse ikke kan treffe
en ny handler.

## Selvhosting-ABI (V9)

`crates/varde-selfhost` er en `cdylib` bygget for `wasm32-wasip1`:

```sh
cargo build -p varde-selfhost --release --target wasm32-wasip1
```

Modulen har ikke filsystem. Verten skriver UTF-8-kilde i `varde_input_ptr()`
(kapasitet `varde_input_capacity()`, 4 MiB), kaller `varde_compile(len)` og leser:

| Eksport | Betydning |
|---|---|
| `varde_compile(len) -> status` | 0 = modul klar, 1 = kildefeil, 2 = ugyldig inndata |
| `varde_result_ptr()` / `varde_result_len()` | `.wasm`-modulens bytes |
| `varde_error_ptr()` / `varde_error_len()` | UTF-8-diagnostikk (engelsk) |
| `varde_input_ptr()` / `varde_input_capacity()` | inputbufferen |

Den eneste importen kompilatoren faktisk kaller, er
`wasi_snapshot_preview1.random_get` (Rusts `HashMap`-frø). En vert må tilby den
eller gi feil; testverten bruker en deterministisk generator, så to bygg av samme
kilde gir byte-identisk modul. Bufferne brukes om igjen ved neste kall.

`just selfhost` bygger modulen og kjører `crates/varde-cli/tests/selfhost.rs` på
`varde-wasm`: hvert eksempel kompileres gjennom modulen, sammenlignes byte for
byte med den native kompilatoren, og utdata kjøres og sjekkes mot `.expected`.
Testene er `#[ignore]` fordi de trenger WASI-artefakten.

Dette er selvhosting i roadmapens forstand: kompilatoren er kompilert til WASM og
kjører på vår egen motor. Det er ikke en bootstrap av en Varde-skrevet
kompilator; se D72.

## Å endre språket

1. Skriv regelen i `docs/spec.md` og valget i `docs/decisions.md`.
2. Legg til parser-/typesjekktilfeller under `tests/`; legg til et eksempel under
   `examples/` hvis det er en språkfunksjon.
3. Laver det i `varde-ir`, kod det i `varde-wasmgen`, og kjør det i `varde-wasm`.
4. Kjør `just check`, deretter `just ci`. Ikke svekk en test for å få grønt.
   Midlertidige grenser føres i `docs/STUBS.md`.

Feilmeldingene ligger i én katalog med engelsk tekst, kode og norsk oversettelse;
`--lang no`/`VARDE_LANG=no` velger den. Fuzzing av parser og formatering skal
være ren.

## Utgivelser

Én gren per milepæl, små commits, tagg `vN` når `just ci` er grønn og
`docs/reports/vN.md` gir hver oppgave minst 4. Oppdater `docs/STATE.md` og
`docs/journal.md` før runden avsluttes.

## V10-status: kompilatoren er skrevet i Varde og bygger seg selv

Varde-kompilatoren ligger i `compiler/*.varde` (51 filer, ca. 33 500 linjer) med
enheten `selfhost/unit.varde`. For hver kilde gir den samme WebAssembly-modul som
Rust-kompilatoren, byte for byte, eller samme diagnostikk (`docs/reports/v10.5.md`,
`docs/reports/v10.6.md`). `just bootstrap` (eller `varde bootstrap` fra roten av
repoet) kjører kjeden: stage0 (Rust) bygger stage1, enheten `VardeKompilator`;
stage1 kjører på `varde-wasm` gjennom V9-minne-ABI-en og bygger stage2; stage2
bygger stage3. Kravet er `stage1 == stage2 == stage3` (964 170 byte; D140), og
deretter kompilerer stage3 testkorpuset som Rust. Ett stadium tar ca. 7 minutter.
`varde build` bruker fortsatt Rust-kompilatoren. Se `docs/milestones/v10.7.md` og
`docs/reports/v10.7.md`.

V10 er delt i V10.1–V10.8 (se `docs/analysis/v10-selfhost.md`). Kompilatoren er fortsatt Rust; det finnes ingen Varde-lexer, -parser, -typesjekk eller -kodegenerator ennå. V10.1-infrastrukturen finnes: byte-I/O, `kompilator`-ABI (returtype `Kompileringsresultat { ok([UInt8]) feil(String) }`, status 0/1/2; `-> [UInt8]` godtas til V10.5, se D78), flerfilspakker, deterministisk symboltabell og et bootstrap-harness-skjelett. Akseptansen om at en Varde-kompilator bygger «hello» er ikke oppfylt; den krever V10.2–V10.6. `just bootstrap` finnes ikke og skal ikke påstås før stage2 og stage3 er byte-identiske.
