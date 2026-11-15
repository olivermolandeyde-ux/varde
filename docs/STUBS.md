<!-- SPDX-License-Identifier: Apache-2.0 -->
# Midlertidige stubber

Ingen `todo!()` eller `unimplemented!()` finnes i koden (clippy nekter dem). Dette er bevisste forenklinger som skal bort:

| Hva | Hvor | Fjernes |
|---|---|---|
| Kodegenerering dekker bare V0-delsettet; alt annet typesjekkes, men gir «cannot generate code for it yet» (E0290–E0293) | `varde-types` (V0-porten), `varde-ir` | V4 |
| `examples/18_moduler.varde` typesjekkes ikke: den importerer en modul fra en annen pakke | `varde-types` | V8 (pakker) |
| `@builtin`-funksjonene i `std/` har ingen implementasjon ennå | `std/`, `varde-rt` | V4–V5 |
| Generiske protokoller (`Sequence<Element>`) sjekkes ikke for krav; `for` virker bare over lister, ordbøker, strenger og områder | `varde-types` | V5 |
| `comptime` sjekkes for renhet bare for `print` og `spawn`; selve kjøringen ved kompilering finnes ikke | `varde-types` | V4 |
| `varde-rt` har bare ABI-konstanter | `varde-rt` | V4 |
| Mock-verten har bare logg; tid, filer, nett, UI og Gates fra kontrakt 0.2 mangler | `varde-host-mock` | V5 |
| `wasmi` kjører testene | `varde-host-mock` | V6 |

Fjernet i V3: typesjekken dekker hele språket.

Fjernet i V2: parseren stopper ikke lenger ved første feil, og feilmeldinger finnes på norsk og engelsk med forslag.
