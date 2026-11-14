<!-- SPDX-License-Identifier: Apache-2.0 -->
# Tredjeparts kode

Ingen tredjeparts kode er kopiert inn i repoet. Avhengigheter hentes av Cargo og er låst i `Cargo.lock`.

| Navn | Versjon | Lisens | Brukes til | Hvor |
|---|---|---|---|---|
| wasmi | 2.0.0 | MIT / Apache-2.0 | Kjøre WASM i tester. Kun testverktøy, fjernes i V6 | `varde-host-mock` |

`wasmi` trekker inn: bitflags, bumpalo, leb128fmt, libm, memchr, spin, unicode-width, wasm-encoder, wasmi_collections, wasmi_core, wasmi_ir, wasmparser, wast, wat (alle MIT og/eller Apache-2.0-kompatible; se `Cargo.lock`).

Krates som skal inn i Tindr (`varde-rt`, senere `varde-wasm` og `varde-aot`) har ingen avhengigheter.

Lisensteksten i `LICENSE` er Apache-2.0 fra apache.org.
