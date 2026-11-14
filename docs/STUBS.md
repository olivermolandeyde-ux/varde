# Midlertidige stubber

Ingen `todo!()` eller `unimplemented!()` finnes i koden (clippy nekter dem). Dette er bevisste forenklinger som skal bort:

| Hva | Hvor | Fjernes |
|---|---|---|
| Parseren stopper ved første feil (ingen gjenoppretting) | `varde-syntax` | V2 |
| Feilmeldinger kun på engelsk, uten rettingsforslag | alle | V2 |
| Språket er bare `fn`, kall og `print("...")` | alle | V2–V4 |
| `varde-rt` har bare ABI-konstanter | `varde-rt` | V4 |
| `wasmi` kjører testene | `varde-host-mock` | V6 |
| Mock-verten har bare logg (ingen UI, filer, nett, tid) | `varde-host-mock` | V1/V5 |
