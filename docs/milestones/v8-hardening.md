<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# V8-herding – kvalitetsrevisjon før V9

## Mål
V8 virker, men tre deler er skjøre: hot reload lekker modulbyttene, en bevart closure kan peke inn i den gamle modulens tabell, og pakke- og språkserververktøyet er tynnere enn rapporten gir inntrykk av. Denne runden gjør dem trygge eller fører dem opp med en ærlig begrunnelse. Ingenting av V8 skal slutte å virke, og V7-gaten skal stå urørt.

## Rekkefølge og risiko

| # | Oppgave | Risiko | Hvorfor denne rekkefølgen |
|---|---|---|---|
| 1 | Eierskap til modulbytes (`Instance::from_owned`) | Middels: én avgrenset `unsafe` i motoren | Høyest risiko fordi feilen er usynlig og vokser per reload |
| 2 | Closure-tabellen ved reload | Høy: kan gi stille feil kall | Avhenger av at instansen eier bytene først |
| 3 | Pakker: reproduserbarhet og kontroll | Lav | Selvstendig, kan gjøres etterpå |
| 4 | Språkserver: hover, omdøping, medlemsfullføring | Middels | Ingen påvirkning på kompilatoren |
| 5 | x86-64-kallkonvensjonen: plan, ikke kode | Lav (bare dokument) | Skal ikke endres blindt |
| 6 | Rapport, STATE, `just ci`, merge og tagg | Lav | Avslutter runden |

## 1. Modulbytes eies av instansen
**Problem.** `crates/varde-host-mock/src/host.rs` gjør `Box::leak(wasm.to_vec())` i `App::load_in` og i `App::reload`. Hver reload lekker hele modulen (typisk 10–100 kB). Motoren låner bytene fordi dekoderen ikke kopierer navn og kode (D36).
**Løsning.** `varde_wasm::Instance::from_owned(Vec<u8>, fuel)` eier en `Box<[u8]>` og gir dekoderen en `&'static [u8]` til den. Blokken flytter seg ikke når instansen flyttes, den er privat og foranderlig bare under konstruksjon, og den slippes sammen med instansen. `unsafe` er begrenset til én funksjon med en skriftlig invariant. `Instance::load` beholdes uendret for lånte bytes (spec-testene og Tindr).
**Test.** `ownership::module_bytes_outlive_the_source_vector` og `ownership::repeated_reloads_do_not_grow_the_heap` (teller allokeringer i testprosessen).

## 2. Closures og reload
**Problem.** En closure er en heap-blokk der `HEADER` inneholder en **tabellindeks** (`lower.rs`, `closure`). `App::reload` kopierer heapen, men indeksen peker inn i den gamle modulens tabell. En closure som ligger i `@tilstand` kan dermed kalle feil funksjon etter reload, og oppsettet av fangete verdier kan leses med feil offset.
**Løsning (valgt).** Reload krever nå at funksjonsindeksrommet og tabellen har samme form: likt antall funksjoner og lik tabellengde. Da peker en bevart indeks på en funksjon med samme plass i den nye modulen. `render` bygger callback-tabellen på nytt, så vertshendelser kan ikke treffe gamle closures. Endres antallet funksjoner (en ny closure, en fjernet funksjon), avvises reloaden med en forklarende feil istedenfor å gjette.
**Restriksjon som står igjen.** To ulike funksjoner med samme signatur kan bytte plass uten at antallet endres. Det kan ikke oppdages fra WASM alene uten en stabil closure-identitet. Det føres i `docs/STUBS.md` og krever en closure-ID i en senere milepæl; til da gjelder regelen «legg ikke til eller fjern funksjoner i en reloadet fil».
**Test.** `hot_reload::a_closure_in_state_survives_a_view_edit` og `hot_reload::reload_refuses_a_changed_closure_table`.

## 3. Pakker
**Problem.** `varde pkg` pakker én fil, og `varde.lock` har ingen avhengighetsgraf fordi `import` mellom pakker ikke typesjekkes.
**Løsning.** Avhengighetsmodellen skrives ned (D65), men implementeres ikke før V9: en pakke er én kildefil med én eller flere enheter, og en avhengighet er en annen `.tindrapp` med navn, kontrakt og fingeravtrykk. Nå gjøres det som faktisk kan bevises: `varde pkg --check` leser en eksisterende `varde.lock` og avviser den hvis kilden, manifestet eller modulen har endret seg; `unpack` avviser ukjente formater og en manifestlengde som ikke stemmer. Format 1 er uendret.
**Test.** `pkg::check_lock_detects_a_changed_source`, `pkg::check_lock_accepts_an_unchanged_source`.

## 4. Språkserver
**Problem.** Full synkronisering, ingen hover, ingen omdøping, ingen typebevisst medlemsfullføring.
**Løsning.** Hover for variabler, funksjoner, parametre, typer og saker fra deklarasjonslisten. `textDocument/prepareRename` og `textDocument/rename` som bare gir seg når navnet løser til nøyaktig én deklarasjon i dokumentet, og som ellers avviser med en feilmelding (ingen halvveis omdøping). Medlemsfullføring etter `.` bruker deklarasjonens type når mottakeren er en variabel med kjent type. Posisjoner er fortsatt UTF-16.
**Test.** Fire nye tester gjennom en ekte `varde lsp`-prosess: `lsp::hover_explains_a_function`, `lsp::rename_rewrites_every_use`, `lsp::rename_refuses_an_ambiguous_name`, `lsp::member_completion_uses_the_declared_type`.

## 5. x86-64-kallkonvensjonen
Ingen kodeendring. D66 skriver ned hvorfor stakken brukes, hva den koster, og hva som må måles før den byttes. Gaten `bench::aot_against_rust` er uendret.

## Akseptansetester
- `ownership::module_bytes_outlive_the_source_vector`
- `ownership::repeated_reloads_do_not_grow_the_heap`
- `hot_reload::a_closure_in_state_survives_a_view_edit`
- `hot_reload::reload_refuses_a_changed_closure_table`
- `pkg::check_lock_detects_a_changed_source`
- `pkg::check_lock_accepts_an_unchanged_source`
- `lsp::hover_explains_a_function`
- `lsp::rename_rewrites_every_use`
- `lsp::rename_refuses_an_ambiguous_name`
- `lsp::member_completion_uses_the_declared_type`
- alle V8-testene og `bench::aot_against_rust` uendret grønne

## Status per 2026-11-17
Alle seks oppgavene er ferdige, `just ci` er grønn, og arbeidet er merget til `main` og tagget `v8.1`.

- [x] 1. `Instance::from_owned` og ingen `Box::leak` i mock-verten
- [x] 2. Reload-kontroll av funksjons- og tabellform, med tester
- [x] 3. `varde pkg --check` og strengere `unpack`
- [x] 4. Hover, omdøping og medlemsfullføring i språkserveren
- [x] 5. D66 om x86-64-kallkonvensjonen
- [x] 6. Rapport, STATE, journal, `just ci`, merge og tagg `v8.1`

Bevis: `crates/varde-wasm/tests/owned.rs`, `crates/varde-cli/tests/ownership.rs`, de to nye testene i `hot_reload.rs`, to nye i `pkg.rs` og fire nye i `lsp.rs`. Rapporten er `docs/reports/v8-hardening.md`.

Etterfølger: `docs/milestones/v8.2.md` løste den siste closure-begrensningen med et fingeravtrykk per tabellplass i en custom section (D67). Taggen `v8.2` merker den runden; denne milepælen er uendret.
