<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# x86-64: argumenter i registre (D66), plan

Dette er en **plan**. Ingen kode er endret. Den bygger på `crates/varde-aot/src/x86_64.rs` slik den står i `e1d76eb`, og på analysen i `aot-slow-path-and-x86.md`.

## 1. Nå-tilstand (lest i koden)
- **Egne kall** (`encode_call`, `encode_call_indirect`): alle argumenter `push`es høyre mot venstre, `call`, resultatene `push`es fra `rax, rdx, rcx, rsi, rdi, r8` og leses tilbake (`write_results`), så `add rsp`. Alt går gjennom stakken i begge retninger, i hvert kall.
- **Prolog** (`encode_function`): `push rbp; mov rbp,rsp`, `push` av alle brukte allokerbare registre, `sub rsp`, stakkgrensesjekk, så `mov rax,[rbp+16+8i]` for hver parameter. Ingen frameless vei, ingen tidlig utgang.
- **Registre:** `INT_MAP = rbx, rsi, rdi, r8, r9, r10, r12, r13, r14` (alle behandlet som callee-saved mellom Varde-funksjoner). Skrap: `rax, rcx, rdx, r11`. Instans: `r15`. `rbp`/`rsp` er ramme.
- **Vertskall** (`encode_host_call`) lagrer allerede `rsi, rdi, r8, r9, r10` (de fem som er caller-saved i SysV) rundt kallet. Altså kjenner backenden allerede de fem som «flyktige mot verten»; den har bare ikke utnyttet det mellom egne funksjoner.
- **Inngang fra vert/emulator:** emulatoren (`tests/support/emu.rs::run_registers`) legger argumentene på stakken og en sentinel som returadresse. Det er den eneste kjente innganger til x86-64-kode i repoet. `docs/tindr-api.md` beskriver bare vertskall *ut* av koden (instans i `rdi`), ikke hvordan Tindr kaller en eksport *inn* på x86-64. Det må avklares (se 5).

## 2. Hva som skal endres
Samme kallkonvensjon som ARM64 (D61), tilpasset x86-64:

| | Heltall | Flyttall | Resultat |
|---|---|---|---|
| Argumenter | `rdi, rsi, rdx, rcx, r8, r9` | `xmm0`–`xmm5` | `rax, rdx, rcx, rsi, rdi, r8` (uendret) |
| Den sjuende og senere | stakken, 8-byte slots (som i dag) | stakken | |

Et kall har høyst seks verdier per klasse i registre; flere går på stakken. Eksisterende grense (≤ 6 verdier i `encode_call`) beholdes i første steg; stakkargumenter over seks hører til steg 4.

### 2.1 Registerklasser: det som må avgjøres først
`rsi, rdi, r8, r9` er både argumentregistre og allokerbare. Hvis de er argumenter, ødelegges de ved hvert kall, så de kan ikke lenger være callee-saved. To valg:

- **(A) Fire flyktige:** `rsi, rdi, r8, r9` blir flyktige; callee-saved blir `rbx, r10, r12, r13, r14` (5). Gjenbruker D80-mekanismen (`allocate_pools` med `volatile`, `crosses_call`, `Op::is_call`) direkte; `INT_MAP` får samme oppbygging som ARM64 (callee-saved først, flyktige sist).
- **(B) Fem flyktige:** i tillegg `r10` (som vertskallet allerede lagrer): 4 callee-saved. Mer til flyktig pool, flere spill over kall.
- **(C) Ingen flyktige:** argumentene leses av inngangen og lagres i callee-saved homes som før; ingenting i allokatoren endres. Enklest, men tilbyr ikke de frameless gevinstene.

**Anbefaling: A.** Det er det laveste tallet som er konsistent med at `rsi, rdi, r8, r9` bærer argumenter, og det er nøyaktig det backenden allerede forutsetter overfor verten. Spillrisikoen (9 → 5 callee-saved) er reell og kan ikke måles her (D41); proxy: antall spill/ord i statikk-rapporten (`static_code_report`) og antall utførte minneaksesser i emulatoren. Hvis spillene øker merkbart for `hash`/`memory`, er C fallbacken.

### 2.2 Kallstedet
1. Les kilde-verdiene som skal i argumentregistre.
2. **Parallell registerflytting** (portes fra `aarch64.rs::parallel_move`, med eksisterende uttømmende enhetstest som mal) til `rdi, rsi, rdx, rcx, r8, r9`. Syklusbryting bruker `r11` (ikke `rax`, som er resultatregister og skrap).
3. `call`; trap-sjekk som i dag.
4. Resultater: i dag via stakken for å unngå at en parallell flytting ødelegger et resultat. Beholdes i steg 1; erstattes med parallell flytting i steg 3.

`rdx`/`rcx` er argumentregistre *og* skrap. Kallstedet må derfor ikke bruke dem som skrap mellom første argumentflytting og `call`. `call_indirect` bruker `rax, rcx, rdx, r11` til indeks og tabelloppslag: det må gjøres **før** argumentene flyttes, med `r11` som bærer av kodeadressen, og indeksen må leses fra sitt hjem, ikke fra `rcx`/`rdx`. Dette er den mest sårbare detaljen og får egen test.

### 2.3 Inngangen
`mov rax,[rbp+16+8i]` byttes med en parallell flytting fra argumentregistrene til parameternes hjem, **før** noe skrap brukes. Etter flyttingen gjelder stakkgrensesjekken som før (rekkefølgen prolog → sjekk → flytting byttes: flyttingen kommer først, ellers ødelegger sjekken `rdx`/`rcx`-argumenter, eller sjekken må bare bruke `r11`). Valg: sjekk med `r11` er ikke nødvendig, siden `cmp rsp,[r15+16]` ikke bruker skrapregistre; rekkefølgen kan bli som i dag.

### 2.4 Frameless blad og tidlig utgang: ikke i dette steget
Registerargumenter gjør dem *mulige* (ingen `[rsp+8+8i]`-lesing), men D80-formen krever også frameless blad uten `push rbp`. Det er en egen endring, designet i steg 5 og ikke startet. Grunn: stakkgrensesjekken og trapveien (`trap_label` → full epilog) antar en intakt ramme.

## 3. Rekkefølge (hvert steg grønt og committet for seg)
1. **Konvensjonen, uten nye flyktige registre (C).** Kallsted og inngang flyttes til registre; `INT_MAP` er uendret og alt er fortsatt callee-saved. Korrekthet bevises før noe annet røres. Her endres bare `encode_call`/`encode_call_indirect`/inngangen + emulatorens inngang (se 5).
2. **Flyktige registre (A):** `INT_MAP` omorganiseres, `allocate_pools` får `volatile = 4`, `Op::is_call` brukes uendret, prologen lagrer færre registre. Vertskallets lagring av `rsi, rdi, r8, r9` kan reduseres til `r10` (ikke gjort før bevist).
3. **Resultater uten stakk** (parallell flytting fra `rax, rdx, rcx, rsi, rdi, r8`). Valgfritt; bare hvis steg 1–2 viser at stakkrundturen dominerer i proxyen.
4. **Syvende argument og senere** på stakken, med kallsted/inngang som ARM64 (`place_args`).
5. **Frameless blad / tidlig utgang** (D80 for x86-64): eget design med stakkgrense- og trap-kontrakt; ikke igangsatt.

## 4. Teststrategi (må være på plass før steg 1)
Alt bevises i emulatoren og i korpuset; ytelse kan ikke måles (D41).
1. **Eksisterende:** `tests/emu.rs` (46), `tests/x86.rs` (4 byte-tester), spesifikasjonskorpuset (6 870 `assert_return`, 157 `assert_trap`) og `every_run_test_matches_the_interpreter_on_x86` må forbli grønne uten svekkelse. Emulatoren ble skrevet mot manualen, ikke mot kodegeneratoren (D41), og det beholdes.
2. **Nye differensialtester** etter modellen i `tests/shrink.rs`, kjørt mot emulatoren: kall med 0–6 argumenter av alle heltalls/flyttallskombinasjoner, argumenter som er hverandres kilder (full permutasjon, sykler: `f(b,a)` fra `a,b`), argumenter som ligger i selve argumentregistrene, argumenter i `rdx`/`rcx`-hjem (steg 2), indirekte kall der indeksen ligger i et argumentregister, rekursjon, resultat-etter-kall med verdier levende over kallet (flyktige register skal aldri holde en verdi over et kall).
3. **Uttømmende `parallel_move`-test** (som på ARM64: alle kilde/mål-kombinasjoner opp til fire verdier med bruk av `r11` som syklusbryter, sammenlignet med en referansemodell).
4. **Orakel:** den plattformuavhengige livstidstesten (`tests/shrink.rs`, orakel over `tests/run` + `examples/`) brukes uendret; den sjekker at ingen verdi i et flyktig register er levende over et kall.
5. **Mutasjonssjekker** (som i D81): bryt hver endring med vilje (feil rekkefølge på flytting, `rdx` brukt som skrap før `call`, flyktig register holdt over kall) og vis at en navngitt test feiler.
6. **Statiske tall som proxy:** ord/byte per funksjon, antall `push`/`pop` per kall, spill, lagrede registre. Rapporteres som *kodemål*, ikke tid.
7. **Fuzz og byte-tester:** `tests/fuzz.rs` og nye byte-mønstre for de nye flyttene.
8. **Bygg for `x86_64-unknown-none`** (`just nostd`) uendret.

## 5. Åpne spørsmål (må avklares før steg 1)
1. **Inngangskonvensjon mot Tindr på x86-64.** Repoet beskriver ikke hvordan en eksport kalles inn. Emulatoren legger argumenter på stakken. Valgene er (i) bytt hele inngangen til registre og skriv det i `docs/FOR-TINDR.md` (ARM64 gjorde det i D61 og kalte det «usynlig» fordi Tindr kaller bare via et vertskall-lag; det er ikke bekreftet for x86-64), eller (ii) generer en liten inngangs-tunk per eksport som tar stakkargumenter og kaller intern konvensjon. **Anbefaling: (i) hvis det bekreftes at Tindr ikke kaller eksporter direkte på x86-64; ellers (ii).** Må leses i `docs/tindr-api.md`/OS-agentens kode (ikke rørt her: `~/Desktop/tindr-os` er utenfor mappen).
2. **Resultatregistre som er allokerbare.** `rsi, rdi, r8` er både resultat 4–6 og kommende flyktige registre. Dagens stakkrundtur skjuler det; steg 3 må ta hensyn til det.
3. **Vertskall med flyktige registre.** `encode_host_call` lagrer `rsi, rdi, r8, r9, r10` rundt kallet; med (A) er dette overflødig for fire av dem, men trygt. Ikke fjern det før steg 2 er bevist.

## 6. Hva som ikke kan bevises her
- Ingen tid: ingen x86-64-maskin (D41). Påstander om fart skal ikke gjøres; kun korrekthet og kodemål.
- Om (A) øker spill på ekte x86-64-maskinvare. Ukjent gevinst, kjent risiko; derfor C først og A som eget steg som kan rulles tilbake uten å røre konvensjonen.

## 7. Anbefaling
Start med steg 1 (konvensjon uten nye flyktige registre) etter at spørsmål 5.1 er avklart. Det er en ren, bevisbar endring med liten risiko og fjerner stakkrundturen i kall. Steg 2 og 5 er separate beslutninger.

## 8. Tillegg: den eksterne inngangs-ABI-en (undersøkt, ikke avgjort)
**Funn i dette repoet (ingen kode endret):**
- Tindr OS-kilden finnes ikke i arbeidsmappen. `~/Desktop/tindr-os` finnes ikke (repoet er flyttet, se `STATE.md`), og jeg har ikke lett utenfor mappen.
- Ingen crate utenom `varde-aot` bruker `varde_aot` (`grep` over `crates/` og alle `Cargo.toml`). Det finnes altså ingen ikke-test kode som kaller inn i generert kode.
- `docs/tindr-api.md` (linje 99) og `docs/FOR-TINDR.md` (0.4) beskriver bare **vertskall ut** av koden (`extern "C" fn(instans, a0..a4)`). Ingen av dem beskriver hvordan en eksport kalles **inn**.
- Generert kode forutsetter instansen i `r15` (x86-64) og `x28` (ARM64), begge callee-saved i plattform-ABI-en. En vanlig `extern "C"`-kall inn i en eksport kan derfor ikke virke: noe må sette `r15`/`x28` og gjenopprette den etterpå. ARM64-trampolinen i `tests/support/aarch64.rs` gjør nøyaktig det (lagrer `x28`, laster instansen, legger argumentene i registre og på stakken, kaller). Det er testkode, ikke Tindrs.
- Den eneste kjente x86-64-inngangen er emulatoren (`tests/support/emu.rs::run_registers`): argumenter på stakken, sentinel som returadresse, `r15` en stand-in.

**Konklusjon:** Tindrs faktiske inngang er ukjent, men en wrapper/trampoline av noe slag *må* finnes, siden instansregisteret ikke kan settes av et rent `extern "C"`-kall. Om Tindrs wrapper legger argumenter på stakken eller i registre er ikke vist.

**Hva som trengs fra Tindr (eksakt):** koden som laster en AOT-modul og kaller en eksport (`start`, `render`, `alloc`, `resume`, `ui_event`) på x86-64: (1) selve inngangstrampolinen/asm-stubben eller inline-asm som setter `r15`; (2) hvordan argumenter plasseres (push/registre) og hvordan returadressen/stakken justeres; (3) hvor `rsp`-grensen (instansord 2) settes; (4) hvordan et trap (instansord 3) leses etter retur.

**Anbefalt design (uavhengig av svaret):** hold den nye registerkonvensjonen **intern** i Varde og la hver eksport få en generert **inngangstunk** med den *nåværende* stakkbaserte ABI-en utad:
- Tunken er en liten funksjon per eksport (eller én per signatur): leser argumentene fra `[rsp+8+8i]`, flytter dem til `rdi, rsi, rdx, rcx, r8, r9` (+ stakk for mer enn seks), og kaller den interne funksjonen.
- Utad endres ingenting: Tindrs wrapper, emulatoren og alle eksisterende tester er uendret og fungerer som regresjonsnett; `FOR-TINDR.md` trenger ingen ny linje om inngangen.
- Interne kall går direkte til den interne inngangen, ikke via tunken, så gevinsten av registerargumenter beholdes. Kost: ett ekstra `call` per eksternt kall og noen få byte per eksport; ikke på varm sti.
- Hvis Tindrs wrapper allerede bruker registre (SysV-lignende), kan tunken droppes og eksportene peke rett på den interne inngangen. Det er en senere forenkling, ikke noe som skal gjettes nå.
- `Code.entries` må skille «ekstern» og «intern» inngang (to offset per eksport), ellers peker eksisterende drivere på feil adresse.

**Testplan for tunken:** (a) alle emulatortester og korpuset kjører uendret gjennom ekstern inngang, (b) en ny test sjekker at ekstern og intern inngang gir likt resultat for 0–6 og >6 argumenter, blandet heltall/flyttall, og trap, (c) byte-mønster for tunken, (d) mutasjon: feil rekkefølge i tunken må felle en navngitt test.

**Avgjørelse som venter på Oliver:** bekreft Tindrs inngang (filene over), eller godkjenn tunk-designet uten å vente. Steg 1 av D66 starter først etter ett av delene.
