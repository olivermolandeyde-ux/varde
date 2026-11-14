# Kontrakten mellom Varde og Tindr

**Versjon 0.1 (utkast).** Første fullstendige versjon skrives i V1.

En Varde-app er en WebAssembly-modul. Den kan bare påvirke verden ved å kalle vertsfunksjoner i importmodulen `tindr`, og hvert kall tar et håndtak som viser at appen har rettigheten.

## Modulen eksporterer
| Navn | Type | Betydning |
|---|---|---|
| `memory` | minne | Appens lineære minne. Verten leser tekst herfra. |
| `main` | `() -> ()` | Startpunkt. |

## Modulen kan importere
| Funksjon | Signatur | Betydning |
|---|---|---|
| `tindr.log_write` | `(håndtak: i32, peker: i32, lengde: i32)` | Skriv én linje UTF-8-tekst til en logg. Verten legger til linjeskift. |

## Håndtak
| Nr. | Type | Gis til |
|---|---|---|
| 1 | Logg | Alle apper ved start |

## Feil
Verten stopper appen (trap) hvis håndtaket ikke er et logg-håndtak, teksten ligger utenfor minnet, eller teksten ikke er gyldig UTF-8.

Maskinlesbar beskrivelse: `api/log.vapi`. Konstantene ligger i kraten `varde-rt`.
