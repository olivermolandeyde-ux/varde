<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Kontrakten mellom Varde og Tindr

**Versjon 0.8.** Alt i kontrakten er implementert i mock-verten (`varde-host-mock`). Endringene fra 0.3 er hodet på AOT-instansen (nederst i dokumentet): vertskalltabellen (0.4), vekstkroken (0.5), `render`-eksporten for hot reload (0.6), callback-nummer bundet til bildet sitt (0.7) og en egen 32-bit bildeparameter (0.8). Hver endring får nytt versjonsnummer og en linje i `docs/FOR-TINDR.md`.

Fasit er filene i `api/*.vapi`. De leses av en parser (`varde_syntax::vapi`) og testes i `vapi::all_api_files_parse`. Denne teksten forklarer dem.

## Grunnregler
1. En Varde-app eller -tjeneste er én WebAssembly-modul. Den kan bare påvirke verden ved å kalle funksjoner i importmodulen `tindr`.
2. **Alt går via håndtak.** Hver vertsfunksjon tar et håndtak som første parameter. Parseren for `.vapi` nekter funksjoner uten.
3. Et håndtak er et `i32` større enn 0. Tallet gjelder bare for denne modulen; verten slår det opp i modulens egen tabell og sjekker typen. Feil type eller ukjent tall stopper modulen (trap). En modul kan altså ikke gjette seg til rettigheter.
4. Håndtakene modulen får ved start, kommer fra `uses`-linjene i kilden (manifestet i `.tindrapp`). Logg-håndtaket er alltid nummer 1. I en *app* er håndtak 2 vinduet (`Ui`), og `uses`-linjene får nummer 3, 4, … i den rekkefølgen de står i manifestet. I en *tjeneste* får `uses`-linjene nummer 2, 3, …. Håndtak som lages senere (en åpnet fil, en `Dir`) får tallene verten velger.
5. Minne som sendes til en `async fn` (buffere, tekst, svarplass) må ligge urørt og gyldig til `resume` er kalt for den operasjonen. Verten leser og skriver i det i mellomtiden.
6. En pågående asynkron operasjon kan ikke avbrytes i 0.3. Varde-koden slipper bare resultatet. Å lukke håndtaket operasjonen går på, avslutter den med status 5.
7. Tekst er UTF-8 og sendes som peker + lengde inn i modulens minne. Verten sjekker grensene og at teksten er gyldig UTF-8; brudd gir trap.

## Modulen eksporterer
| Navn | Type | Betydning |
|---|---|---|
| `memory` | minne | Modulens lineære minne. |
| `main` | `() -> ()` | Startpunkt for programmer med `fn main` (ingen UI, ingen meldinger). |
| `start` | `() -> ()` | Startpunkt for apper og tjenester: kalles én gang etter oppstart. En app tegner første tre her. |
| `render` | `() -> ()` | Apper: tegner hele treet på nytt fra tilstanden appen har nå, uten å initialisere den. Kalles etter hot reload (0.6). |
| `resume` | `(op: i32, status: i32, value: i64)` | Svar på et asynkront kall (se under). |
| `alloc` | `(len: i32) -> i32` | Verten ber om plass i modulens minne for data den skal levere. |
| `ui_event` | `(callback: i32, generation: i32, ptr: i32, len: i32)` | Brukeren gjorde noe i UI-et. `callback` er ugjennomsiktig; `generation` er bildet det hører til (0.8). |
| `gate_message` | `(gate: i32, request: i32, ptr: i32, len: i32)` | En melding kom til en tjeneste. |

## Tre slags vertsfunksjoner
| Slag i `.vapi` | Oppførsel |
|---|---|
| `fn` | Returnerer med en gang. |
| `async fn` | Returnerer med en gang med et operasjonsnummer (`i32`). Senere kaller verten `resume(op, status, value)` nøyaktig én gang. `status` 0 betyr ok, og `value` er resultatet som står etter `->` i `.vapi`. |
| `blocking fn` | Kan vente før den returnerer. Varde-kompilatoren tillater dem bare i `blocking`-kode, og Tindr skal bare tilby dem til tjenester, aldri til apper med UI. Den har ingen `resume`, så en feil gis som et negativt resultat: `-status` (se under). |

## Statuskoder
| Kode | Betydning |
|---|---|
| 0 | Ok |
| 1 | Finnes ikke |
| 2 | Ikke tillatt (håndtaket dekker ikke dette) |
| 3 | Ugyldig argument (for eksempel `..` i et filnavn) |
| 4 | I/O-feil |
| 5 | Lukket |
| 6 | Tidsavbrudd |
| 7 | Tjenesten krasjet |

En synkron funksjon som skal gi et håndtak, gir 0 hvis den feiler.

En `blocking fn` returnerer med en gang den er ferdig, uten `resume`. Feiler den, er resultatet `-status` med kodene over (D34). Varde gjør det om til den samme `VertsFeil` som et asynkront kall ville gitt, så `try fil.lesAltNå()` kaster `finnesIkke` når filen mangler og `ioFeil` når lesingen feiler.

## Delene
| Fil | Håndtak | Innhold |
|---|---|---|
| `api/core.vapi` | – | `main`, `start` og `resume`. |
| `api/log.vapi` | `Log` | `log_write`: én linje tekst til loggen. Verten legger til linjeskift. |
| `api/time.vapi` | `Clock` | Klokkeslett, monoton tid, asynkron og blokkerende venting. |
| `api/files.vapi` | `Files`, `Dir`, `File` | `Files` er appens eget lagringsområde. `Dir` er én mappe og alt under, aldri noe over. Navn med `..`, ledende `/` eller NUL avvises med kode 3. `file_size_now` og `file_read_now` er de blokkerende formene for tjenester (`File.lesAltNå`). |
| `api/net.vapi` | `Net`, `Response` | HTTP GET og lesing av svaret i biter. |
| `api/ui.vapi` | `Ui` | Appen beskriver visningen som et tre av noder; verten eier layout, tegning og inndata. |
| `api/gate.vapi` | `Gate` | Meldinger til og fra tjenester, og overlevering av håndtak. `gate_attach` tar håndtaket som rått `i32` fordi det kan være av hvilken som helst type; verten sjekker at det er et levende håndtak i modulen. |
| `api/media.vapi` | `Camera`, `Microphone`, `VideoStream`, `AudioStream` | Opptak av bilde og lyd. Tindr viser brukeren at opptak pågår så lenge en strøm er åpen. |

### UI-treet
Appen kaller `ui_begin`, så `ui_node` for hver node (med en `id` appen velger og holder stabil mellom oppdateringer), `ui_text`/`ui_hint`/`ui_prop`/`ui_on` for innhold, og til slutt `ui_commit`. Noder som ikke ble nevnt, fjernes. Verten sammenligner med forrige tre og tegner bare det som er endret.

| `kind` | Node | | `prop` | Egenskap | | `event` | Hendelse |
|---|---|---|---|---|---|---|---|
| 1 | Kolonne | | 1 | avstand | | 1 | trykk |
| 2 | Rekke | | 2 | stil | | 2 | endret (data = ny tekst) |
| 3 | Tekst | | 3 | utfylling | | | |
| 4 | Knapp | | 4 | verdi (av/på) | | | |
| 5 | Tekstfelt | | | | | | |
| 6 | Avkrysning | | | | | | |

Avstander og utfylling er trinn, ikke piksler: 0 ingen, 1 `.xs`, 2 `.s`, 3 `.m`, 4 `.l`, 5 `.xl`. Tindr bestemmer hva trinnene betyr på skjermen.

### Tjenester og supervisjon
En tjeneste er en egen modul. En klient har en `Gate` til den og sender forespørsler med `gate_call`. Tjenesten får `gate_message` og svarer med `gate_reply`. Krasjer tjenesten (trap), får alle ventende kall status 7, og Tindr starter den på nytt etter `restart`-regelen i manifestet. Klientens `Gate` peker da på den nye instansen.

## Mock-verten
`varde-host-mock` implementerer hele kontrakten 0.3 på utviklermaskinen: UI som tekst-tre, filer i en midlertidig mappe (både asynkrone og blokkerende kall), nett og klokke styrt av testen, og tjenester som kan krasje og startes på nytt. Kameramodulene i `api/media.vapi` er ikke koblet til ennå (se `docs/STUBS.md`).

## AOT-instansen (0.5, D51 og D52)
Kjører Tindr en modul som AOT-kode i stedet for i tolken, får den et *instanshode* av 64-biters ord som kjøretiden og den genererte koden deler:

| Ord | Innhold |
|---|---|
| 0 | Adressen til modulens lineære minne |
| 1 | Minnets størrelse i byte |
| 2 | Laveste stakkadresse koden kan bruke (0 slår grensesjekken av) |
| 3 | Fellekode fra forrige kall (0 = ingen) |
| 4 | Adressen til tabellen for `call_indirect` (16 byte per oppføring: typeindeks, kodeadresse), eller 0 |
| 5 | Lengden av den tabellen |
| 6 | Adressen til **vertskalltabellen**: 8 byte per importert funksjon, med adressen til vertsfunksjonen |
| 7 | Adressen til **vekstkroken** (se under), eller 0 |
| 8 … | Modulens globale verdier, 8 byte hver |

En vertsfunksjon kalles direkte med instansen som første argument: `extern "C" fn(instans: *mut u64, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64) -> u64`. På x86-64 går instansen i `rdi` og verdiene i `rsi`, `rdx`, `rcx`, `r8`, `r9`; på ARM64 i `x0` og `x1`–`x5`. Resultatet kommer i `rax`/`x0`. Høyest fem argumenter og ett resultat; flyttall avvises foreløpig. Verten eier tabellen og skriver adressen i ord 6 før koden kalles; `varde_aot::runtime::layout` lar ord 6 og 7 stå tomme.

### Vekst (0.5)
`memory.grow` kaller vekstkroken i ord 7 med instansen og antall sider: `extern "C" fn(instans: *mut u64, delta: u64) -> u64`. Kroken eier allokeringen, så den må utvide minnet, skrive ny base i ord 0 og ny størrelse i ord 1, og returnere den gamle størrelsen i sider. Er ord 7 null, gir `memory.grow` -1. Tindr kan reservere adresseområdet når modulen lastes og la kroken bare justere ord 1, slik testene i `crates/varde-aot` gjør.

## Hot reload (0.6)
En app eksporterer `render` i tillegg til `start`. `render` beskriver hele treet på nytt fra tilstanden som ligger i modulens minne; det er `start` som lager tilstanden og tegner første gang. Tindr kan dermed bytte visningskoden mens appen kjører:

1. Last den nye modulen i en fersk instans, og krev at den eksporterer `render`.
2. Krev at data-segmentene slutter på samme offset, at antallet globale verdier er likt og at minnet har samme størrelse. Ellers må appen startes på nytt: tilstanden kan ikke flyttes trygt når heapen begynner et annet sted.
3. Kopier minnet fra data-slutten og utover, og alle globale verdier, fra den gamle instansen til den nye.
4. Kall `render` på den nye instansen.

Ventende vertsoperasjoner må være ferdige før byttet; lukningene deres tilhører den gamle koden. Det samme gjelder en app som er midt i en hendelse. `App::reload` i `crates/varde-host-mock/src/host.rs` gjør nøyaktig dette og avviser alt annet med en feil i stedet for å miste tilstand.

**Callback-numre og bilder (0.8).** `ui_begin` får bildets nummer, og `ui_on` returnerer et callback-nummer som hører til det bildet. Tindr lagrer nummeret sammen med bildenummeret og sender begge tilbake i `ui_event`. Etter en ny `render` (vanlig omtegning eller hot reload) er nummeret utløpt: `ui_event` ignorerer det i stedet for å la det treffe en annen handler som har fått samme tabellindeks. Nummeret er 32-bit og økes med én per bilde, så det går ikke rundt i praksis (over to milliarder bilder). Tindr bør uansett forkaste hendelser som venter på et bilde som er borte. Denne garantien ble utvidet i V8.5. Testene `hot_reload::changed_view_keeps_the_count`, `hot_reload::reload_refuses_a_module_with_another_layout` og `hot_reload::reload_refuses_while_an_operation_is_pending` beviser begge sider.

## Interne kall i generert kode (ikke en kontraktsendring)
Fra V7 går argumenter mellom Varde-funksjoner i `x0`–`x5` og `d0`–`d5` på ARM64, med den sjuende og senere av hver klasse på stakken, og resultatene kommer i de samme registrene (D61). Dette er usynlig for Tindr: vertskall-ABI-en (`x0` = instans, verdiene i `x1`–`x5`) og instanslayouten er uendret, så dette er usynlig for Tindr. Kontrakten står på **0.6** på grunn av `render` (se over); `docs/FOR-TINDR.md` har linjen for den. x86-64 bruker fortsatt stakken for egne kall til porten er gjort.
