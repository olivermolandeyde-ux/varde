<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Til OS-agenten (Tindr)

Én linje per endring i kontrakten. Nyeste nederst.

| Kontrakt | Varde-tagg | Hva du må gjøre |
|---|---|---|
| 0.1 | `v0` | Ingenting ennå. Dette er bare et utkast med én funksjon: `tindr.log_write(håndtak, peker, lengde)`. Håndtak 1 er standardloggen. Se `docs/tindr-api.md`. Første ordentlige versjon kommer med `v1`. |
| 0.2 | `v1` | Fortsatt ingenting å bygge. Les `docs/tindr-api.md` og `api/*.vapi` og si fra (til Oliver) hvis noe ikke passer med Tasks/Gates i kjernen: særlig at håndtak er `i32` per modul, at `uses`-håndtak får nummer 2, 3, … i manifestrekkefølge (logg er 1), at asynkrone kall svares med `resume(op, status, value)`, at buffere må ligge urørt til `resume`, og at UI sendes som et node-tre. Kontrakten låses først i V5. |
| 0.2 | `v3` | Ingen endring i kontrakten. To ting å vite: (1) håndtak kan gis videre fra en tjeneste til den som kaller (D19), så en app kan bruke håndtak som ikke står i manifestet dens, men bare via tjenester den har `uses` for; (2) typesjekken stopper nå kode som prøver å lage håndtak eller blokkere i UI, men Tindr må fortsatt sjekke håndtakstallene ved hvert kall, fordi en WASM-modul ikke kan stoles på. |
| 0.3 | `v5` | Kontrakt 0.3 er låst. Bygg disse delene: (1) Håndtak: 1 er loggen. I en *app* er 2 vinduet (`Ui`), så `uses`-linjene starter på 3; i en *tjeneste* starter de på 2. (2) Modulen eksporterer `start`, `alloc`, `resume` og `ui_event` (apper) eller `gate_message` (tjenester); `main` bare for `fn main`. (3) UI: `ui_begin`/`ui_node`/`ui_text`/`ui_hint`/`ui_prop`/`ui_on`/`ui_commit`; `ui_on` bruker et tall appen velger på nytt ved hver omtegning, og `ui_event(callback, ptr, len)` svarer på det. (4) Meldinger over en `Gate` bruker formatet i D32 (meldingsnummer + felt, svar med status først). (5) `blocking fn` returnerer uten `resume`, og en feil er `-status` (D34); tilby dem bare til tjenester. (6) `file_size_now`/`file_read_now` er nye i `api/files.vapi`. (7) `api/media.vapi` er skrevet, men ikke koblet til i Varde ennå: ikke bygg den delen før V6. Se `docs/tindr-api.md` for alle detaljer og statustabellen. |
| 0.4 | `v7` | AOT-koden trenger et større instanshode: ord 6 er nå adressen til vertskalltabellen, og globalene starter på ord 7 (byte 56) i stedet for 48. Tabellen har 8 byte per importert funksjon, med adressen til vertsfunksjonen. Signaturen er `extern "C" fn(instans: *mut u64, a0..a4: u64) -> u64`: instansen i `rdi`/`x0`, verdiene i `rsi`,`rdx`,`rcx`,`r8`,`r9` / `x1`–`x5`, resultatet i `rax`/`x0`; høyest fem argumenter og ett resultat, og ikke flyttall ennå. Verten eier tabellen og skriver adressen i ord 6. `varde_aot::runtime::layout` fyller ikke ord 6. Se `docs/tindr-api.md`, avsnittet om AOT-instansen. |
| 0.8 | `v8.5` | `ui_begin` tar nå bildets nummer som andre argument, og `ui_event` tar det som andre argument: `ui_event(callback, generation, ptr, len)`. Tindr lagrer bildenummeret sammen med callback-nummeret fra `ui_on` og sender begge tilbake. Et nummer fra et eldre bilde ignoreres av modulen; Tindr bør uansett forkaste hendelser som hører til et bilde som er borte. Nummeret er 32-bit og går ikke rundt i praksis. Ingen endring i `start`, `render`, `alloc` eller `resume`. |
| 0.7 | `v8.4` | Callback-nummeret fra `ui_on` er nå bundet til bildet som lagde det: etter en ny `render` ignorerer `ui_event` gamle numre i stedet for å la dem treffe en annen handler. Nummeret er ugjennomsiktig; Tindr skal forkaste hendelser som hører til et bilde som er borte, og aldri tolke eller lagre nummeret på tvers av bilder. Ved hot reload sammenlignes nå også globale typer og importsignaturer, ikke bare antallet. Ingen endring i eksportenes signaturer. |
| 0.6 | `v8` | Apper eksporterer nå `render`: den tegner hele UI-treet på nytt fra tilstanden uten å initialisere den. Bruk den til hot reload: last den nye modulen, krev likt data-slutt, likt antall globale verdier og lik minnestørrelse, kopier minnet fra data-slutten og utover og alle globale verdier fra den gamle instansen, og kall `render`. Ventende vertsoperasjoner må være ferdige først. Ellers: start appen på nytt. Detaljer i `docs/tindr-api.md`, avsnittet «Hot reload». |
| 0.5 | `v7` | `memory.grow` går nå gjennom en vekstkrok i instansord 7: `extern "C" fn(instans: *mut u64, delta: u64) -> u64`. Kroken eier allokeringen, må oppdatere ord 0 (base) og ord 1 (størrelse i byte) og returnere gammel størrelse i sider. Er ord 7 null, gir `memory.grow` -1. Globalene starter på ord 8 (byte 64). Enkleste Tindr-løsning: reserver adresseområdet når modulen lastes, og la kroken bare justere ord 1. |

## AOT-resultater (D81)
Ingen ny kontraktsversjon. Les et `i32`-resultat fra AOT-kode som de lave 32 bitene av `rax`/`x0`: de øvre 32 bitene er uspesifiserte (som i AAPCS64), fordi en funksjon som returnerer en `i32` som allerede ligger i `x0` ikke lenger nullstiller dem. Verten skal ikke lese hele registeret som `u64` for et `i32`-resultat. Det samme gjelder `i32`-argumenter: send dem gjerne nullutvidet, men koden forutsetter det ikke.

## x86-64: intern kallkonvensjon og inngangstunk (D82)
Ingen ny kontraktsversjon, og den eksterne inngangen er **uendret**: kalleren pusher argumentene (siste først), kaller, og resultatene kommer i `rax`, `rdx`, `rcx`, `rsi`, `rdi`, `r8` / `xmm0`–`xmm5` som før; trap-koden står i instansord 3. Hver funksjon har nå en liten tunk først i koden (`Code.entries[i]`, det du allerede bruker) som flytter argumentene til en intern registerkonvensjon og kaller kroppen (`Code.internal[i]`). Du skal fortsatt bruke `Code.entries` for eksporter og for indirekte-tabellen (`runtime::layout`); bruk **ikke** `Code.internal`. To ting å vite: (1) `rsi`, `rdi`, `r8` og `r9` er nå ødelagt ved retur (som plattform-ABI-en alltid har tillatt for en vanlig `extern "C"`-funksjon); (2) instansen skal fortsatt ligge i `r15` ved inngang. Fra D83/D84: koden lagrer selv det den trenger over eksterne kall (`r10` rundt `memory.grow`-kroken), så verten kan overskrive alle caller-saved registre. Fra D84 kalles vertsfunksjonene og kroken med `rsp` 16-byte justert, slik System V krever (multiplum av 16 rett før `call`), uansett hvordan verten justerte kallet inn i en eksport; koden justerer og gjenoppretter `rsp` selv. Den eksterne inngangen og kontrakten er uendret. Dette er ikke verifisert mot Tindrs egen inngangskode, som ikke har vært tilgjengelig; hvis den antar at `rsi`/`rdi`/`r8`/`r9` bevares, må den lagre dem selv.

## Kompilatormodulen (V9, ABI 1)

V9 legger til `target/wasm32-wasip1/release/varde_selfhost.wasm`: kompilatoren
bygget som WebAssembly for Tindr. Det er ikke en ny kontraktsversjon (kontrakten
er fortsatt 0.8), men et eget modul-ABI. Tindr må:

1. laste modulen på `varde-wasm` (den bruker bare MVP-instruksjoner og
   `wasi_snapshot_preview1.random_get`; gi den deterministiske bytes eller en
   feil).
2. skrive UTF-8-kilde i bufferen fra `varde_input_ptr`, høyst
   `varde_input_capacity` (4 MiB) bytes.
3. kalle `varde_compile(len)`: 0 = modul klar, 1 = kildefeil, 2 = ugyldig
   inndata.
4. lese `varde_result_ptr`/`varde_result_len` (WASM) eller
   `varde_error_ptr`/`varde_error_len` (UTF-8-diagnostikk, engelsk) før neste
   kall, siden bufferne brukes om igjen. Begge bufferne tømmes ved starten av hvert
   kall (Varde-enheter og Rust-modulen oppfører seg likt), så bufferen som ikke
   hører til statusen er tom.

Modulen har ingen fil-, nett-, klokke- eller UI-tilgang. Den kompilerer hele
filer; `--unit`, `pkg`, `fmt` og `lsp` ligger fortsatt i CLI-en på verten.
`just selfhost` kjører beviset på vår egen motor.

### Kompilatormodulen skrevet i Varde (V10.7)

`varde bootstrap` (fra roten av repoet, ca. 15 minutter) skriver `stage3.wasm`
til `target/bootstrap/`: den samme kompilatoren skrevet i Varde, bygget av seg
selv, med samme eksporter som over (`varde_input_ptr`, `varde_input_capacity`,
`varde_compile`, `varde_result_ptr/len`, `varde_error_ptr/len`, `varde_live`).
Forskjeller fra Rust-modulen: den importerer bare `tindr.log_write` (ingen
WASI, ingen `random_get`); feiltekstene er den fulle rapporten
(Rusts `report`: kode og melding, `<input>:linje:kolonne`, kildelinjen med markør og forslag, engelsk, D165); modulen kompilerer
filer med én enhet (eller ingen), og en fil med flere enheter gir E0295 siden
ABI-en ikke har et enhetsnavn. Den er ca. 240 ganger tregere enn Rust-modulen
(1,8 s mot ca. 430 s for kompilatorens egen kilde på `varde-wasm`). Rust-modulen
over er fortsatt den som `just selfhost` bruker.

## Lisens (D100)
Ingen ny kontraktsversjon. Varde er nå under VTL 1.0, den samme lisensen som Tindr OS (`LICENSE`). Alle filer har `SPDX-License-Identifier: LicenseRef-VTL-1.0`, også krates som skal inn i Tindr (`varde-rt`, `varde-wasm`, `varde-aot`). Ingen kode er endret. Taggene `v0`–`v9` er utgitt under Apache-2.0 og forblir det. Hvis `tindr-os` sjekker lisensen til krates den henter, må den godta `LicenseRef-VTL-1.0`.
