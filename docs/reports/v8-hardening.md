<!-- SPDX-License-Identifier: Apache-2.0 -->
# Rapport V8-herding – kvalitet før V9

## Hva runden var
V8 ble merget og tagget med alle tester grønne. Denne runden gikk gjennom de tre stedene der V8 var skjørt: eierskapet til modulbyttene ved reload, gyldigheten til closures som ligger i heapen etter reload, og verktøyene rundt pakker og språkserver. Målet var ikke mer funksjonalitet, men at det som finnes er trygt eller førstått og dokumentert.

## 1. Modulbytes eies av instansen
Motoren dekoder modulen uten å kopiere navn og kode (D36), så `Instance` låner bytene. Mock-verten trengte dem lenger enn kallet og gjorde `Box::leak` i `App::load_in` og `App::reload`; hver reload la igjen en hel modul.

Nå har `varde_wasm::Instance` et privat `Option<Box<[u8]>>`. `Instance::from_owned(Vec<u8>, fuel)` dekoder fra den eide blokken og beholder den så lenge instansen lever. Det er én `unsafe` i motoren, med invarianten skrevet i koden: en `Box<[u8]>` beholder adressen når den flyttes, feltet er privat uten setter, og det er deklarert sist slik at det slippes etter modulvisningen. `Instance::load` for lånte bytes er uendret, siden spec-kjøreren og Tindr bruker den.

Bevis:
- `owned::module_bytes_outlive_the_source_vector`: original `Vec` er borte, `invoke("main")` virker fortsatt.
- `owned::a_borrowed_instance_still_works`: `load` oppfører seg som før.
- `ownership::repeated_reloads_do_not_grow_the_heap`: en tellende allokator i testprosessen ser under 32 KiB vekst over 50 reloads, og minnet faller når appen slippes. Den gamle koden la igjen minst én modul per reload, altså godt over grensen.

## 2. Closures og reload
En closure er en heap-blokk der `HEADER` er en tabellindeks, og kallet går gjennom `call_indirect`. Heapen ble kopiert ved reload, men indeksen hørte til den gamle modulen. `render` bygger callback-tabellen på nytt, så hendelser registrert av verten er trygge; tilstand som selv er en closure var det ikke.

Valget er en kontrollerbar kompatibilitetsregel (D64, oppdatert): reload krever likt antall funksjoner og lik tabellengde i tillegg til datalayouten. Da peker en bevart indeks på samme plass i den nye modulen. Endres formen, avvises byttet med en forklarende feil, og appen står urørt.

Bevis:
- `hot_reload::a_closure_in_state_survives_a_view_edit`: closure i `@tilstand` gir 6, trykk gir 8, visningsteksten byttes, gir 8, nytt trykk gir 10.
- `hot_reload::reload_refuses_a_changed_closure_table`: en ny hendelses-closure med samme statiske data avvises med «closure table», og appen virker etterpå.
- `hot_reload::changed_view_keeps_the_count` og de to andre V8-testene er uendret grønne.

Resten står i `docs/STUBS.md`: to funksjoner med samme signatur kan bytte plass uten at antallet endres. Å fange det krever en stabil closure-identitet i modulen, som er en egen oppgave.

## 3. Pakker
`varde pkg` pakker fortsatt én fil, fordi `import` mellom pakker ikke kompileres. Det er begrunnet i D65 med en modell for V9 (pakke = kildefil med enheter, avhengighet = `.tindrapp` med navn, kontrakt og fingeravtrykk, sortert låsefil).

Det som kunne gjøres nå uten å gjette:
- `varde pkg --check` bygger pakken på nytt og sammenligner `varde.lock` byte for byte. En endret kilde gir «varde.lock is out of date».
- `unpack` avviser en container som ikke har en WASM-modul, ikke bare en med feil header.
- Format 1 er uendret, så eksisterende `.tindrapp`-filer leses som før.

Bevis: `pkg::check_lock_accepts_an_unchanged_source`, `pkg::check_lock_detects_a_changed_source`, den utvidede `pkg::tindrapp_holds_manifest_and_module`, og CLI-testen som kjører `pkg --check` både før og etter en endring.

## 4. Språkserveren
Nytt: hover, `prepareRename`/`rename` og medlemsfullføring etter `.`.

- Hover viser signaturen fra kilden for funksjoner (`fn hils(navn: String) -> String`) og `var navn: Type` der annotasjonen finnes.
- Omdøping gir endringer for alle ord i dokumentet som løser til samme deklarasjon. Finnes samme navn i en annen deklarasjon, avvises hele omdøpingen; ingen halvveis omskriving.
- Etter `.` vises bare medlemmer av mottakerens deklarerte type, ikke nøkkelord. Det krever en enkel annotasjon (`let p: Punkt`), ikke inferens.

Bevis, alle gjennom en ekte `varde lsp`-prosess med JSON-RPC: `lsp::hover_explains_a_function`, `lsp::rename_rewrites_every_use`, `lsp::rename_refuses_an_ambiguous_name`, `lsp::member_completion_uses_the_declared_type`. De fire V8-testene er uendret grønne, også UTF-16-kolonnetellingen.

Grenser: bare én åpen fil (omdøping rører ikke andre filer), ingen `self.`-fullføring, ingen semantiske tokens eller kodehandlinger, fortsatt full synkronisering.

## 5. x86-64-kallkonvensjonen
Ingen kodeendring. Den kan ikke måles nativt her (D41), så et bytte ville vært gjetting. D66 fører kostnaden og en måleplan: baseline i emulatoren, seks argumenter i registre, resten på stakken, sammenligning mot tolken og mot Rust, og 2x-gaten urørt. Benchmarkgaten er ikke endret.

## Karakterer
| Oppgave | Karakter | Grunn |
|---|---:|---|
| 1. Eierskap til modulbytes | 5 | Én begrunnet `unsafe`, `Box::leak` borte, lekkasjetest med målt tak |
| 2. Closures ved reload | 4 | Formen kontrolleres og er testet; samme antall funksjoner er ikke en full identitet |
| 3. Pakker | 4 | Kontroll og integritet på plass; avhengighetsgrafen er utsatt med en skrevet modell |
| 4. Språkserver | 4 | Hover, omdøping og medlemsfullføring med ekte RPC-tester; én fil, enkel annotasjon |
| 5. x86-64-plan | 4 | Dokumentert og målbart planlagt, ingen måling denne runden |
| 6. Dokumentasjon | 5 | D65–D66, STUBS, STATE, journal og denne rapporten stemmer med koden |

Ingen oppgave er under 4.

## Bevis
`just ci` er grønn med `CI_EXIT=0`: fmt, clippy med `-D warnings`, `varde fmt --check`, alle workspace-tester (69 «test result: ok»), spec-korpuset på begge arkitekturer, fuzz-røyktesten, benchmarkene og `nostd`-byggene. Benchmarken står på 1,25x (`hash`), 1,29x (`memory`) og 1,93x (`recursion`), altså samme gate som V7 uten endring. Den første CI-kjøringen feilet i `fmt::cli_fmt_check_and_write`, fordi `--check` ble fjernet fra alle kommandoer og ikke bare fra `pkg`; rettelsen er at flagget bare leses når kommandoen er `pkg`, og hele CI ble kjørt på nytt etterpå.

## Gjenstår
- Stabil closure-ID i modulen, så en flyttet funksjon kan oppdages og migreres.
- Avhengighetsgraf for pakker når `import` kompileres (V9).
- Typebevisst fullføring uten annotasjon, `self.`, flere filer og kodehandlinger i språkserveren.
- x86-64-kallkonvensjonen etter D66-planen.
