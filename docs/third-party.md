<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Tredjeparts kode

Ingen tredjeparts kode er kopiert inn i repoet. Avhengigheter hentes av Cargo og er låst i `Cargo.lock`.

Repoet har ingen tredjepartsavhengigheter i bygget: verken kompilatoren, motoren eller testverten bruker andres kode.

| Navn | Versjon | Lisens | Brukes til | Hvor |
|---|---|---|---|---|
| Unicode-tegnegenskaper (White_Space, Alphabetic, tall) | Unicode 17.0.0, slik Rust 1.99.1 leverer dem | Unicode License v3 (data) | Lexerens tabeller for mellomrom og navn (D107), generert fra Rusts `char`-metoder | `compiler/unicode.varde` |
| WebAssemblys spec-testkorpus | `main`, hentet 2026-11-15 (38 filer) | Apache-2.0 (`test/`) | Offisielle `.wast`-tester (data, ikke kode) | `tests/spec/` |

Krates som skal inn i Tindr (`varde-rt`, senere `varde-wasm` og `varde-aot`) har ingen avhengigheter.

Varde selv er under VTL 1.0 (`LICENSE`, proprietær, D100). Spec-testkorpuset over er under Apache-2.0; lisensteksten står i `tests/spec/LICENSE.spec`.
