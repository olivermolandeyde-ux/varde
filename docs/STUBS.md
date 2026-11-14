<!-- SPDX-License-Identifier: Apache-2.0 -->
# Midlertidige stubber

Ingen `todo!()` eller `unimplemented!()` finnes i koden (clippy nekter dem). Dette er bevisste forenklinger som skal bort:

| Hva | Hvor | Fjernes |
|---|---|---|
| Typesjekk og kodegenerering dekker bare V0-delsettet; resten gir «cannot generate code for it yet» (E0290–E0293) | `varde-types`, `varde-ir` | V3–V4 |
| Feilmeldinger fra typesjekken har ikke forslag til retting ennå | `varde-types` | V3 |
| `varde-rt` har bare ABI-konstanter | `varde-rt` | V4 |
| Mock-verten har bare logg; tid, filer, nett, UI og Gates fra kontrakt 0.2 mangler | `varde-host-mock` | V5 |
| `wasmi` kjører testene | `varde-host-mock` | V6 |

Fjernet i V2: parseren stopper ikke lenger ved første feil, og feilmeldinger finnes på norsk og engelsk med forslag.
