# Midlertidige stubber

Ingen `todo!()` eller `unimplemented!()` finnes i koden (clippy nekter dem). Dette er bevisste forenklinger som skal bort:

| Hva | Hvor | Fjernes |
|---|---|---|
| Parseren stopper ved første feil (ingen gjenoppretting) | `varde-syntax` | V2 |
| Feilmeldinger kun på engelsk, uten rettingsforslag | alle | V2 |
| `varde-rt` har bare ABI-konstanter | `varde-rt` | V4 |
| `wasmi` kjører testene | `varde-host-mock` | V6 |
| Mock-verten har bare logg; tid, filer, nett, UI og Gates fra kontrakt 0.2 mangler | `varde-host-mock` | V5 |
| Typesjekk og kodegenerering dekker bare V0-delsettet; resten gir «cannot generate code for it yet» | `varde-types`, `varde-ir` | V3–V4 |
