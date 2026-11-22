<!-- SPDX-License-Identifier: Apache-2.0 -->
# Rapport: x86-64 ABI-revisjon etter D66/D82 (D83)

Avgrenset revisjon, ikke en milepæl. Ingen x86-64-tid er målt (D41). Tindrs egen inngangskode er fortsatt ikke sett; alt under er bevist i emulatoren (som nå modellerer System V), ikke på maskinvare.

## Eksakt årsak
Varde-konvensjonen holder `rbx, r10, r12, r13, r14` som callee-saved verdi-hjem. System V AMD64 lar en vanlig `extern "C"`-funksjon overskrive `r10` (og `rax, rcx, rdx, rsi, rdi, r8–r11` og alle SSE-registre). Vertskall lagret `rsi, rdi, r8, r9, r10` rundt kallet. `memory.grow`-kroken (instansord 7) er også en System V-funksjon, men koden lagret ingenting rundt den (`crates/varde-aot/src/x86_64.rs`, `Op::MemoryGrow`). En verdi i `r10` som var levende over `memory.grow` ble derfor ødelagt. Før D82 gjaldt det også `rsi, rdi, r8, r9`; D82 gjorde dem flyktige, så bare `r10` var igjen. Emulatoren lot hver vert la alle registre stå urørt, så ingen test kunne se det; at de eksisterende testene fortsatt er grønne med en klobrende emulator viser at ingen av dem hadde en verdi i `r10` over kroken.

## Eksterne kallgrenser (alle `call`-instruksjoner i `x86_64.rs`)
| Grense | Plattform-ABI lar callee overskrive | Varde forventer bevart | Lagret/gjenopprettet | Status |
|---|---|---|---|---|
| Vertskall (`Op::Call` til import) | `rax, rcx, rdx, rsi, rdi, r8–r11`, xmm0–15, flagg | `rbx, r10, r12–r14`, `r15`, `rbp`, `rsp`; verdier lever aldri i `rsi/rdi/r8/r9` over et kall | `rsi, rdi, r8, r9, r10` (de fire er overflødige siden D82, `r10` er nødvendig) | riktig |
| `memory.grow`-kroken | samme sett | samme | før: ingenting. nå: `r10` rundt kroken (bare på kroksiden, ikke uten krok) | **rettet (D83)** |
| `call_indirect` | Varde-tunk/kropp: ingenting utover Varde-konvensjonen | `rbx, r10, r12–r14` (callee lagrer dem), `rsi/rdi/r8/r9` ikke levende over kall | ingen lagring nødvendig | riktig. Tabellen skal holde kodeadresser (eksterne tunk-adresser); en System V-funksjon i tabellen støttes ikke (feil konvensjon), selv om emulatoren godtar en vertsadresse der |
| Direkte kall (intern) | Varde-kropp, bare volatile + skrapregistre | som over | callee lagrer callee-saved den bruker | riktig (tester: 12 levende verdier) |
| Ekstern inngang (vert → Varde) | verten kan anta at `rbx, rbp, r12–r15, rsp` bevares | de samme | prolog/epilog lagrer det kroppen bruker; tunken rører ingen av dem | riktig (ny test) |
| Trap-retur | som inngangen | | felles epilog | riktig |

Andre eksterne kroker finnes ikke: instansordene er brukt til tabellen (6), kroken (7) og trap-kode (3); resten er data. Alle flyttall bor i rammen (ingen SSE-allokering), så at SSE-registre overskrives har ingen følge, og emulatoren overskriver dem nå også.

## Rettelsen
`SYSV_CLOBBERED_CALLEE_SAVED = [r10]` (avledet av `INT_MAP`; enhetstest feiler hvis `INT_MAP` endres uten at listen følger) pushes før `mov rsi, delta` og poppes rett etter `call r11`, på vertssiden av grenen. Generert kode: `41 52` (`push r10`) og `41 5A` (`pop r10`) rundt kroken; ingenting annet endres (ikke vertskallet, ikke ARM64, ikke ekstern inngang). Alternativet å gjøre `r10` flyktig (fire callee-saved, flere spill) ble ikke valgt (D83).

## Emulatoren
`host_call` overskriver nå `rcx, rdx, rsi, rdi, r8, r9, r10, r11` og alle xmm med mønsteret `0xBAD0C10B…` etter at verten er kjørt (kun `rax` får resultatet). `rbx, rbp, rsp, r12–r15` kommer tilbake intakte. Ny driver `run_and_dump` gir registerfilen ved siste `ret`.

## Nye tester (`crates/varde-aot/tests/abi.rs`, `src/x86_64.rs`)
- `values_live_across_an_external_call_survive_a_system_v_host`: 2 grenser × 6 størrelser × alle argumentplasseringer (≈ 90 programmer), alle konstanter levende over kallet; krever at `r10` faktisk holder en levende verdi i > 50 av dem.
- `a_callers_values_survive_a_callee_that_calls_an_external_function`: to rammer som begge bruker `r10`.
- `an_external_entry_returns_the_system_v_callee_saved_registers_intact`: `rbx, rbp, r12–r14` forhåndssatt, `r15` og stakken balansert ved retur.
- `the_emulator_clobbers_caller_saved_registers_and_keeps_callee_saved_ones`: håndassemblert sonde, uavhengig av kodeneratoren.
- `the_registers_a_system_v_host_may_clobber_are_exactly_the_saved_ones`: vakter `INT_MAP`.

## Bruddsjekker
| Brudd | Resultat |
|---|---|
| Før rettelsen (tester skrevet først) | `Grow n=6 d=0`: 6535 i stedet for 7562; begge pressure-testene feilet |
| Rettelsen fjernet | 2 tester feiler |
| `r10` fjernet fra vertskallets lagring | 1 test feiler (vertsgrensen) |
| Rettelsen fjernet **og** klobringen i emulatoren fjernet | pressure-testene *består* (feilen er usynlig uten modellen); sondetesten feiler |
| `rbx` ikke lagret i prologen | inngangstesten og nestingstesten feiler |

## Resultater
`just check` exit 0. `just ci` exit 0 (ARM64-benchmark: hash 1,26x, memory 1,31x, recursion 1,34x, mål 2x; ARM64 uendret). `cargo test --release -p varde-aot`: 131 bestått, 0 feilet. `just slow` og `just selfhost` hver for seg exit 0.

## Gjenstående usikkerhet
1. **Stakkjustering (målt, ikke rettet).** Ved 127 av 128 eksterne kall i testene er `rsp` ikke justert slik System V krever (`(rsp + 8) % 16 == 0` ved inngang til verten). Varde-koden justerer aldri stakken. En vert med SSE-justerte stakklagringer kan feile. Rettelsen er dynamisk justering ved hvert eksternt kall; en egen, større endring som ikke er gjort her.
2. **Tindrs inngangskode er ikke sett.** Antakelsene om hvilke registre verten bevarer og hvordan eksporter kalles er den dokumenterte stakkkonvensjonen, ikke Tindrs implementasjon.
3. Ingen x86-64-måling (D41), og emulatoren sjekker ikke justering eller flagg.
4. Vertskallets lagring av `rsi, rdi, r8, r9` er overflødig siden D82; ikke fjernet.

## Filer
`crates/varde-aot/src/x86_64.rs`, `tests/abi.rs` (ny), `tests/support/emu.rs`, `docs/decisions.md` (D83), `docs/STUBS.md`, `docs/FOR-TINDR.md`, `docs/journal.md`, `docs/STATE.md`, denne rapporten.
