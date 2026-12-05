<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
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
1. **Stakkjustering (målt i D83, rettet i D84, se tillegget nederst).** Ved 127 av 128 eksterne kall i testene er `rsp` ikke justert slik System V krever (`(rsp + 8) % 16 == 0` ved inngang til verten). Varde-koden justerer aldri stakken. En vert med SSE-justerte stakklagringer kan feile. Rettelsen er dynamisk justering ved hvert eksternt kall; en egen, større endring som ikke er gjort her.
2. **Tindrs inngangskode er ikke sett.** Antakelsene om hvilke registre verten bevarer og hvordan eksporter kalles er den dokumenterte stakkkonvensjonen, ikke Tindrs implementasjon.
3. Ingen x86-64-måling (D41), og emulatoren sjekker ikke justering eller flagg.
4. Vertskallets lagring av `rsi, rdi, r8, r9` er overflødig siden D82; ikke fjernet.

## Filer
`crates/varde-aot/src/x86_64.rs`, `tests/abi.rs` (ny), `tests/support/emu.rs`, `docs/decisions.md` (D83), `docs/STUBS.md`, `docs/FOR-TINDR.md`, `docs/journal.md`, `docs/STATE.md`, denne rapporten.

## Tillegg: stabeljustering ved eksterne kall (D84)

### Det eksakte brudd
System V AMD64 krever at `rsp` er et multiplum av 16 umiddelbart før en `call`. Vertskall og `memory.grow`-kroken ble kalt uten at koden justerte stakken; i testene var 127 av 128 eksterne kall feil (alle `Grow`/`Host`-programmene, 8 modulo 16 før kallet). Justeringen ved et eksternt kall bestemmes av to ting Varde ikke styrer:
1. **Inngangen.** Den eksterne konvensjonen sier ingenting om hvordan verten justerer sitt eget kall. Pusher verten `n` argumenter flytter det `rsp` med `8n`, så paritet avhenger av `n`.
2. **Rammen.** Etter inngangen kommer `push rbp`, `k` lagrede registre og `sub rsp, size`; vertskallet pusher dessuten fem lagringer og kroken én. Alt er multipler av 8, så justeringen er en fast funksjon av rammens paritet, ikke noe koden tilstreber.

Det ene riktige kallet var kjeden «ytre funksjon kaller indre funksjon som kaller kroken» (`a_callers_values_survive_a_callee_that_calls_an_external_function`): to rammer med motsatt paritet opphevet hverandre. Det er tilfeldighet, ikke egenskap.

### Hvilke grenser berøres
| Grense | Krever justering? | Før | Nå |
|---|---|---|---|
| Vertskall (`Op::Call` til import) | ja (System V-funksjon) | feil | justert (`call_external`) |
| `memory.grow`-kroken | ja | feil | justert (`call_external`) |
| `call_indirect` | nei: tabellen holder eksterne Varde-tunker | ingen krav | uendret |
| Direkte/interne kall | nei | ingen krav | uendret |
| Tunk → kropp | nei (intern) | ingen krav | uendret |
| Ekstern inngang (vert → tunk) | ingen krav fra oss; verten kan stå skjevt | uendret | uendret, og uavhengig av justeringen siden hvert eksternt kall justerer selv |
| Andre eksterne funksjonspekere | finnes ikke: instansordene er tabellen (6), kroken (7) og trap-koden (3) | | |

### Valgt strategi og hvorfor
Dynamisk justering rett før hvert eksternt kall (D84, alternativ B), i stedet for statisk justering av alle rammer og interne kall (A) eller bare i tunken (C). B er riktig uansett inngangsjustering, uansett midlertidige pushes (`pass_args`, resultater, vertskallets lagringer) og uansett rekursjon, og berører bare de to stedene som kaller ut. A og C ville endret hver sti som rører stakken. Eksterne kall har ingen stakkargumenter (høyst fem registerargumenter), så ingenting må kopieres mens stakken flyttes. `r10`-lagringen rundt kroken (D83) ligger utenfor justeringen: `push r10`, justert kall, `pop r10`.

### Generert kode (hvert eksternt kall; før: `call r11`, 3 byte)
```
48 89 E0                 mov rax, rsp          ; det gamle rsp
48 83 E4 F0              and rsp, -16
48 83 EC 10              sub rsp, 16           ; plass til det gamle rsp, rsp forblir 16-justert
48 89 84 24 00000000     mov [rsp], rax
49 FF D3                 call r11
48 8B A4 24 00000000     mov rsp, [rsp]        ; tilbake til det gamle rsp
```
30 byte i stedet for 3, fem instruksjoner mer. `rax` er fri her (et eksternt kall tar ikke argument i `rax`) og bærer resultatet ut. Ingen annen kode er endret. Ikke målt (D41).

### Emulatoren
`host_call` krever `(rsp før kallet) % 16 == 0`, feiler kjøringen ellers med en melding om feiljustering, og logger `rsp` per eksternt kall (`take_external_calls`). Valideringen er alltid på. Testene sjekker loggen en gang til selv, slik at de ikke er avhengige av at emulatorens egen feil fanger det.

### Nye tester (`crates/varde-aot/tests/abi.rs`)
- `external_calls_are_aligned_for_every_argument_count_and_entry_alignment`: 10 signaturer (0, 1, 6, 7 og 10 heltallsargumenter, 7 flyttall, blandet 9, 14 og 17 verdier), begge grensene, heltall og flyttall, og en vert som står rett og en som står 8 byte skjevt.
- `aligned_calls_survive_internal_calls_with_stack_arguments`: en ytre funksjon videresender parameterne (også stakkargumentene) til en indre som kaller ut.
- `aligned_calls_survive_indirect_calls`: `call_indirect` til en funksjon som kaller ut.
- `nested_external_calls_in_a_recursion_are_all_aligned`: et eksternt kall på hvert nivå av en rekursjon (dybde 0–9).
- `the_emulator_rejects_a_misaligned_external_call_on_its_own`: håndassemblert, uten generert kode.
- Alle kjøringer sjekker i tillegg stakkbalanse ved retur, `rbx/rbp/r12–r14/r15` intakte (de eldre `r10`-testene fortsetter i `values_live_across_...`), og at minst ett eksternt kall faktisk ble sjekket.

### Bruddsjekker (alle felt av navngitte tester)
| Brudd | Resultat |
|---|---|
| Ingen justering ved vertskall | 6 tester feiler |
| Ingen justering ved kroken | 5 feiler |
| `and rsp, -16` fjernet | 6 feiler |
| Gammelt `rsp` ikke gjenopprettet | 6 feiler (stakken forskyves) |
| Justeringen fjernet **og** emulatorens egen feil slått av | 5 feiler, inkludert via den uavhengige loggsjekken; sondetesten for emulatoren feiler også |
Før rettelsen feilet 7 av 9 abi-tester, 3 emu-tester og spesifikasjonskorpuset (grow).

### Resultater (D84)
`just check` exit 0. `just ci` exit 0 (ARM64-benchmark uendret: hash 1,26x, memory 1,32x, recursion 1,33x, mål 2x). `cargo test --release -p varde-aot`: 136 bestått, 0 feilet. `just slow` og `just selfhost` hver for seg exit 0.

### Gjenstående usikkerhet
1. Tindrs inngangskode er fortsatt ikke sett; verten kan fortsatt stå vilkårlig ved inngang, men det betyr ikke noe for eksterne kall lenger.
2. Ingen x86-64-måling (D41). Kostnaden på fem instruksjoner per eksternt kall er ikke målt.
3. Emulatoren sjekker bare `rsp`-justering, ikke flaggene eller `rax` for variadiske funksjoner; vertskallene er ikke variadiske.
4. Bevist i emulatoren, ikke mot en ekte vert.
