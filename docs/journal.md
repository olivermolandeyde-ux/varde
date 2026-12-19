<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Journal

## 2026-11-14 – V0 Grunnmur
- Repo opprettet, masterprompten lagret ordrett som `AGENTS.md`.
- Verktøy funnet på maskinen: cargo/rustc 1.99.1, just 1.58.0, rustup 1.29.1, bare-metal-målene er installert. Ingenting måtte installeres.
- Workspace med sju krates. Delsett: `fn`, kall uten argumenter, `print("...")`, `//`-kommentarer.
- `wasmi` 2.0.0 valgt som testverktøy (D1). Egen deterministisk fuzzer i stedet for cargo-fuzz (D2).
- Benchmark fant en ekte feil: strenger ble internert med lineært søk, 100 000 linjer tok 2,66 s. Byttet til `HashMap`, nå 40 ms.
- `just ci` grønn. V0 tagget.
- Fersk underagent satte karakterer: 3 på mock-verten (4 GiB-allokering før grensesjekk) og 3 på docs (karakterer og tagg manglet). Begge rettet, nye tester lagt til. Rapporten viser både opprinnelig karakter og rettingen.

## 2026-11-14 – V1 Spesifikasjon (del 1)
- Språkvalg D7–D12 skrevet før spec. `docs/spec.md` dekker alle delene milepælen krever.
- `varde-syntax` skrevet om: ny lexer (interpolasjon, tall, nøstede kommentarer, norsk modus), fullt AST, parser for hele grammatikken. Typesjekk og IR godtar fortsatt bare V0-delsettet og sier «cannot generate code for it yet» for resten.
- Funn underveis: (1) en linje som starter med `.` i en `match`-arm uten krøllparenteser må starte neste arm, ellers leses `.rektangel(...)` som medlemsoppslag på forrige arm. Lagt inn som regel i spec. (2) Dybdegrense 256 ga stack overflow i debug-bygg på testtråder (2 MB). Satt til 100 i parser og spec. (3) `Stabel<Int>()` i uttrykk er ikke lov (typeargumenter utledes); eksempelet ble rettet og regelen skrevet inn.
- V0-testene som hadde to setninger på én linje uten `;` fikk `;` (ny grammatikk krever skille). Ingen test er fjernet.
- 22 eksempler parses. Benchmark: 100 317 linjer fullt språk parses på 79 ms.

## 2026-11-14 – V1 Spesifikasjon (del 2)
- Kontrakt 0.2: `.vapi`-format med parser i `varde_syntax::vapi`, åtte filer i `api/`. Parseren nekter vertsfunksjoner uten håndtak som første parameter.
- Fersk underagent ga 3 på fem oppgaver (EBNF avvek fra parseren, og hull i spec om capabilities, blokkering, tjenester og moduler) og fant ekte feil: `v as? Int ?? 0` ble avvist, 300 000 ledd `1+1+…` ga stack overflow, `else if` over 100 ledd ble avvist, og noen feilspenn endte midt i et tegn.
- Rettet: `?` må stå inntil typen; trehøyde måles og begrenses til 1000 (D14); `else if` leses i løkke; nøkkelord er lov etter `.`; `blocking` i funksjonstyper; ett direktiv per fil; spenn ender alltid på tegngrense (fuzzeren sjekker det nå, og lager lange og dype inndata).
- Spec: skrev inn konstruktører, protokollverdier og kast, closures og sykler, hva som kan sendes i meldinger, håndtaksnummer, `print` og renhet, avbryting, blokkerende funksjonsverdier, én melding om gangen, navneoppslag, inngangspunkt, `catch`-typing, bibliotekets navn (D13), og at meldingskall alltid kan feile (D15).
- Kamera og mikrofon lagt inn i kontrakten (`api/media.vapi`), siden mål 1 nevner dem.
- Lærdom: en test jeg skrev selv var feil (kjede i *høyre* operand er grunn, ikke dyp). Sjekk hva treet faktisk blir før en test påstår noe om dybde.

## 2026-11-14 – V2 Syntaks (del 1)
- Feilkatalog: hver engelsk melding har kode og norsk tekst i én tabell. Meldinger lages fortsatt på engelsk der feilen oppdages; katalogen slår opp kode og oversettelse. Fuzzeren og en egen test feiler hvis en melding mangler.
- `varde build/run` skriver nå `error[E0205]: ...` med kildelinje og `^` under feilen; `--lang no` eller `VARDE_LANG=no` gir norsk.
- Debug-testene fikk stack overflow igjen da `Diagnostic` vokste. Målte stack per konstruksjon: opptil 2,3 MB i debug, 384 KB i release. Løst med `opt-level = 1` for `varde-syntax` i dev (maks 448 KB). Ny test parser det dypeste lovlige inndata av hver sort på en tråd med 1 MiB stack; bekreftet at den feiler uten rettingen (D16).
- Fra nå: commit-trailer er `Claude Opus 5.5` (endret av systemet).
- Feilgjenoppretting: setning eller medlem med feil hoppes over til neste linje på samme parentesnivå; deklarasjon med feil til neste linje som starter en deklarasjon. Alltid minst ett token fram, så løkka kan ikke henge. Fuzzeren sjekker at `parse_all` avslutter, holder grensen og er enig med `parse` om første feil.
- Funn: når lexeren bare hoppet over et ugyldig tegn, klaget parseren på neste linje (`var x = §`). Løst med et feiltoken som parseren godtar som plassholder-uttrykk. Parserfeil på samme linje som en lexerfeil droppes som følgefeil.
- Forslag til retting: fem typer. Testen bruker hvert forslag på kilden og krever at resultatet parses uten feil. Funn: `a b` foreslo `as` (ett tegn unna); ingen gjetting for navn under tre tegn.
- Fuzzingen gikk fra 22 til 112 s: lexeren registrerte ubegrenset mange feil på store søppel-inndata, og hver kostet et linjeoppslag (kvadratisk). Lexeren stopper nå etter 50 feil, som parseren.
- `varde fmt` er token-basert (D17). Parseren legger igjen merker for generiske `<>`, prefiks-operatorer, `.m`-kortform, `for`-ets `in` og `?` på typer. Etter formatering parses resultatet og sammenlignes med originalen; er treet ulikt, skrives ingenting (E0501).
- Sikkerhetsnettet fanget to ekte feil før de nådde brukere: direktivet ble limt inn i en kommentarlinje, og `Int??` ble skrevet `Int ??` (som er `??`-operatoren). Begge rettet med tester. Fuzzeren fant den andre.
- Fuzz-testen hadde selv en feil: den brukte `.expected`-filer som frø, og en tom fil ga deling på null. Filteret på `.varde` manglet.
- Lang fuzzing: 2 000 000 inndata per mål, alt rent (parser, fmt, vapi).

## 2026-11-15 – V2 Syntaks (del 2)
- 181 parsertilfeller som filer; forventet feil og posisjon skrevet for hånd. 173 stemte første gang. Av de åtte avvikene var tre mine tellefeil, fem var svakheter i parseren (feil ved filslutt pekte på tom linje; for mange `?` pekte på feil sted). Rettet.
- Spec §14 har nå kodelisten, generert fra katalogen; en test sjekker at de er like.
- Demo med tre feil viste en følgefeil: uavsluttet `(` i en overhoppet setning slukte blokken. Rettet med parentes-stabel.
- V2-gjennomgang (fersk underagent): 3 på forslag til retting, 4 på gjenoppretting, norsk modus og fuzzing. Rettet alt; underagentens egen mutasjonsfuzzing fant `3 .25` og norsk-modus-feil som min fuzzer ikke fant. Lærdom: fuzz-testen må ikke svelge feil (`if let Ok`), og muterte eksempler er et godt frø.
- V2 tagget.

## 2026-11-15 – V3 Typer (del 1)
- Repoet flyttet til `~/Developer/varde` (D18).
- Typesjekken skrevet: internerte typer, deklarasjonstabell, tosidig sjekk med ukjente som løses ved unifisering, mønstre og dekningssjekk for `match`, regler for async/try/blokkering/håndtak/`vis`.
- Standardbiblioteket er Varde-kilde i `std/` (`@builtin`, `@alias`, `@property`, `@handle`). Grammatikken utvidet: attributter på protokollkrav.
- Eksemplene avslørte sju mangler i sjekken på første forsøk (event-closures må få endre tilstand, brukernavn må skygge bibliotek, `self` i `extend String`, `extend [Int]` gjelder bare `[Int]`, `Int("42")`, interpolasjon av alle verdier, `Type` for comptime). Alle rettet.
- Fuzz: ingen krasj, men 9 ganger tregere fordi standardbiblioteket bygges for hver sjekk.

## 2026-11-15 – V3 Typer (del 2)
- 241 testtilfeller fant en krasj i dekningssjekken og sju andre feil; rettet.
- Akseptansetester for mål 1 og 3, mutasjonsfuzzing gjennom typesjekken, benchmark (100 000 linjer på ~0,2 s).
- Fersk underagent: 2 på standardbibliotek/@handle, capability og blokkering, 3 på structs/mut fn og tjenester. Ekte hull: `@builtin` i brukerkode laget håndtak fra ingenting; tjenestens vanlige funksjoner kunne kalles fra UI og blokkere; blokkerende closures slapp ut av tjenestekode; `mut fn` på `let`. Alt rettet med tester, pluss ti mindre funn.
- Under rettingen: rekursivt enum gjorde dekningssjekken eksponentiell (11 s); protokollsykler ga stack overflow i medlemsoppslag. Begge rettet. Fuzzeren fant det siste, men kunne ikke si hvilken inndata; `VARDE_FUZZ_TRACE` lagrer nå inndataen.
- Andre angrep på mål 1 og 3 (fersk underagent, ~200 programmer): `as?` sjekket ingenting og kunne vaske `blocking` bort eller gi håndtak. Rettet; D19 og D20 skrevet. V3 tagget.

## 2026-11-15 – V4 Kodegenerering (del 1)
- IR med WASM-form, koder, og runtime skrevet som IR-funksjoner i modulen (D21–D24): allokator med frilister, referansetelling, levende-teller, strenger, tall til tekst etter D24.
- Lavering fase 1: tall med overflytsjekk (også små typer og `UInt64`), flyttall, logikk med kortslutning, tekst og interpolasjon, variabler, `if` som verdi, `while`/`for` over områder og tekst, `break`/`continue`/`guard`/`defer`, rekursjon, konstanter og standardverdier hos den som kaller (D20). Alt annet gir E0294 i stedet for feil kode.
- Fire nye kjøretester med forventet utdata regnet for hånd; alle stemte første gang. Kjøretestene krever nå 0 levende objekter etter `main`.
- Felletestene fant en ekte feil: overflytsjekken for `UInt64 * UInt64` hadde `select`-argumentene i feil rekkefølge, så riktige produkter ga felle. Rettet.
- D25: skift med for stort eller negativt antall gir felle.
- V0-porten og V0-formatet er fjernet. Testene som bare gjaldt V0-porten er flyttet: «ikke støttet, ikke feilkompilert» gjelder nå laveringen (`tests/lowering.rs`); resten dekkes av typesjekkens testtilfeller. Vertstestene lager nå kallet til `log_write` selv i stedet for å lappe kompilert kode.

## 2026-11-15 – V4 Kodegenerering (del 2)
- Structs med copy-on-write: en skriving går gjennom en `unique`-funksjon per type som kopierer blokken hvis den er delt. Metoder låner `self`; en `mut fn` får `self` og gir den tilbake som ekstra resultat.
- `weak`-felt holder objektets svake celle; `free` nuller cellen. Lekkasjetest: sterk sykel lekker 2 objekter (som spec sier), med `weak` 0.
- Enums uten data er bare casenummeret (`i32`); med data en blokk med case og felt. `match` tester først og binder etterpå, så et mislykket mønster aldri må rydde. Variabler fra `if let` deklareres og nulles først, så en senere betingelse som feiler kan slippe dem.
- Fire nye kjøretester (structs, klasser, Optional, enums) med forventet utdata regnet for hånd; alle stemte første gang, også lekkasjesjekken.

## 2026-11-15 – V4 Kodegenerering (del 3)
- Lister er blokker med lengde, kapasitet og 8-byte-plasser; `arr_reserve` gir en unik blokk med plass (kopierer en delt, dobler en full). Ordbøker er lister av `(nøkkel, verdi)`-par: enkelt og deterministisk, men lineært oppslag (notert i STUBS).
- D26: tekstform for sammensatte verdier. En tekstfunksjon lages per type ved behov.
- Tekstmetoder og tall fra tekst er runtime-funksjoner. Utdata fra eksempel 22 (FNV-hash) sjekket mot en uavhengig utregning i Python.
- To nye kjøretester (lister/ordbøker, tekstmetoder) med håndregnet forventning; begge stemte første gang.
- Closures: en blokk med tabellindeks og fangede verdier; kroppen blir en egen funksjon som får blokken som siste argument. En `var` som en closure i samme funksjon nevner, lever i en celle, så begge ser samme variabel (spec §6). Eksempel 04 og 11 gir riktig utdata; kjøretesten `closures` stemte første gang.
- Én feil underveis: resultatlisten i `map`/`filter` fikk elementets WASM-type (`i64`) i stedet for pekerens. WASM-validering i verten fanget den med en gang.
- Protokoller: statisk utsending når mottakertypen er kjent, ellers boks med typenummer og en fordeler per protokollmetode. Fordelerne bygges om til slutt i en løkke til ingen nye typer eller funksjoner dukker opp, siden en ny funksjon kan pakke en ny type inn i en protokollverdi. Eksempel 10 og 21 stemmer; kjøretesten `protocols` stemte første gang. Underveis: et protokollkrav uten kropp er merket `builtin`, så kallet havnet i feil gren. Funnet med et nytt feilsøkingsflagg (`VARDE_DEBUG_NOT_YET` gir stakkspor fra stedet som ga E0294).
- Feil (D27): globalt feilregister, sjekk etter hvert kall til en `throws`-funksjon. Fant en hull i typesjekken: `catch ParseFeil.tom` (med typenavn) fikk typen `ERROR`, så mønsteret ble aldri sjekket. Rettet med ny melding og testtilfelle. Alle 15 eksempler med `main` kjører nå med riktig utdata (sjekket for hånd mot kilden).
- Fant en ekte feil ved å se på koden: WASM nullstiller lokale variabler bare når funksjonen starter, så en `for` over tekst eller liste inne i en annen løkke startet runde to der den slapp. Kjøretest `nested_loops` viser det; rettet.
- Optimalisering: folding regner ut overflytsjekket regning bare når den ikke flyter over, så fellen blir igjen. Inlining av `retain`/`release` overalt gjorde modulene større; nå inlines bare funksjoner med én bruker eller som er svært små. Alle kjøretester gir samme utdata med og uten optimalisering, og blir 6–80 % mindre.
- Alle 15 eksempler med `main` har nå en `.expected`-fil skrevet for hånd fra kilden; `examples::all_main_examples_run` krever riktig utdata og 0 levende objekter. 22 nye kjøretester (41 i alt), alle med håndregnet forventning.
- Fuzzing av kodegenereringen (muterte gyldige programmer, bygget med og uten optimalisering, kjørt og sammenlignet) fant fire feil på kort tid: (1) typesjekken sjekket ikke grenene i `if` mot forventet type, så `-> Int` med `else { "x" }` ble godtatt; (2) samme for `do`/`catch`; (3) `x != nil` der `x` ikke er valgfri ga ugyldig WASM; (4) en `do` der alle veier går ut av funksjonen ga ugyldig WASM uten optimalisering. Alle rettet med testtilfeller. Differansetesten krever nå at også den uoptimaliserte bygget kjører.
- Benchmarken med hele kjeden viste at én stor `main` fikk over 50 000 lokale variabler (hver mellomverdi sin egen), mer enn verten godtar. Nytt pass deler plasser mellom lokale med levetider som ikke overlapper. Første versjon hadde løkkeregelen snudd; kjøretestene og eksemplene fanget det straks.
- Lengre codegen-fuzz fant to hull til i typesjekken (`x >> "tekst"` ble godtatt; `do` der kroppen alltid går ut fikk typen `Never` selv om en `catch` gir verdien). Rettet med testtilfeller. 10 000 innganger rene etterpå.

## 2026-11-15 – V4 gjennomgang 1
- Fersk underagent kjørte testene selv og skrev 75 egne programmer. Karakter 2 på lister/ordbøker (ordbok delt og så endret mistet oppføringer og ødela minne: `unique_at` kjente bare lister, ikke ordbøker), 3 på Optional (`a?.m()` ga E0294), 3 på lekkasjetester og rapporten. Andre funn: `as?` mellom Int og Float, kastende funksjon som verdi, `UInt32(tegn)`, `== nil` på ikke-Equatable (typesjekken), `varde run` skrev ikke ut det som var skrevet før en felle, lekkasje når `try` kaster midt i et uttrykk.
- Alt rettet, hvert funn med en kjøretest (`dict_cow`, `optional_chain`, `review_fixes`, `throw_midway`, `cli::run_shows_what_was_printed_before_a_trap`). Feil midt i uttrykk: verdier som allerede er laget, holdes i en lokal (`hold`) som feilveien slipper.
- Fuzzeren sjekker nå også at et program som kjører ferdig har 0 levende objekter, og bytter oftest et token mot et av samme slag: 7,6 % av mutantene kompilerer (før 2 %). 100 000 innganger: 7 377 kjørte ferdig, ingen forskjell mellom optimalisert og ikke, ingen lekkasje. Fant `defer { return }`, som ga uendelig rekursjon i laveringen: nå en typefeil (E1127, E1128; `defer` kan ikke forlate skopet det kjører i).

## 2026-11-15 – V4 gjennomgang 2
- Ny fersk underagent (110 egne programmer) ga 3 på oppgave 6, 8, 11 og 12; resten 4–5. Funn: `Float32`-literaler ble ikke avrundet til 32 bit (`0.1` skrev `0.1`, ikke `0.100000001490116`, og `x == Float32(1)/Float32(10)` ble usant); `==`/`<` på egne structs og enums ga E0294; `.some(3)` som uttrykk ga E0294; mange uttrykk lekket ved `try` som kaster midt i uttrykket (metodemottakere og argumenter, felttilordning, sammenligning, closure-kall, enum- og struct-konstruksjon, indeksering, protokollverdier).
- Alt rettet. D28: `==` og `<` er strukturelle. Feilveien: mottakeren og tidligere argumenter holdes i lokaler (`temps`) som feilveien slipper; konstruksjoner, tupler og literaler bruker `stash`. Test `throw_midway2` har 18 av reviewerens tilfeller, og kjøretesten krever 0 levende objekter.
- Fuzz (100 000 innganger i tung kjøring) fant to ting til: `fn f<T: T>` (en generisk parameter brukt som grense) ga stakkoverflyt i sjekkeren, nå en egen feil (E1130; grenser må være protokoller), og sporingen av fuzz-inndata skrives nå før sjekken, siden overflyt skjer der.

## 2026-11-15 – V5 Vertskontrakt (del 1–3)
- Enheter (D29): hver `app` og `tjeneste` blir sin egen WASM-modul; `varde build FIL --unit NAVN` (og `--enhet` som norsk alias) velger. Håndtak: 1 logg, 2 vindu i en app, `uses` fra 3 (app) eller 2 (tjeneste). Modulen eksporterer `start`, `alloc`, `resume`, `ui_event` og `gate_message` der det trengs.
- Håndtaksmetodene i `std/tindr.varde` er koblet til importene i `api/*.vapi`: logg, klokke og dato, filer (mappe/åpne/opprett/fjern/les/skriv/størrelse), nett og svar. Tekst går som peker + lengde i en cachet strengblokk.
- UI (D30): `vis` blir en funksjon som skriver treet med `ui_begin` … `ui_commit`; node-id-er er stien fra roten, hendelser er indekser i en tabell som bygges på nytt ved hver omtegning. `@tilstand` setter en skitten-flagg, og `resume`/`ui_event` tegner på nytt når den er satt. `if`/`for` i `vis`, komponenter, `Tekstfelt`, `Avkrysning`, `stil`/`utfylling`/`avstand` virker. Eksempel 17 (Gjøremål) testes med trykk, skriving og avkrysning.
- Async (D31): `async fn` blir to funksjoner: en startfunksjon som lager ramme og oppgave, og en stegfunksjon som hopper over alt før gjenopptakspunktet. `await` på vertskall registrerer operasjonsnummeret, verten svarer med `resume`, og planleggeren er en kø i modulen. `spawn`, `Task.verdi` og `første` virker; `await` inne i `if`, `while`, `for`, `match`, `do`/`catch` og `guard` er testet, også når feil kastes over et `await`.
- Tjenester (D32): meldinger over `Gate` med et enkelt binært format, én melding om gangen (testen `one_message_at_a_time` viser at en handler som venter blokkerer køen), krasj gir status 7 til ventende kall, og `restart .alltid`/`.aldri` styrer omstarten. Klienten beholder gaten.
- Mock-vert (D33): `Host`/`World` med tekst-UI (trykk, skriving, avkrysning), temp-mappe for filer, falskt nett (`set_page`), klokke testen flytter, og tjenester som kan drepes og startes på nytt. Tjenester får et eget budsjett per melding (`SERVICE_FUEL`), siden de kan gjøre blokkerende arbeid.
- Feil underveis: `wasmi` i debug-bygg brukte 25 s på primtallseksempelet og senere krasjet stakken med `opt-level = 3`; riktig verdi er 1 (målt, D16-stil). Eksempelet teller til en million og er derfor `#[ignore]` i vanlige kjøringer og tas av `just slow` i `just ci`. `--enhet` fantes ikke; flagget er `--unit` med norsk alias.

## 2026-11-15 – V5 ferdig
- Blokkerende fillesing i tjenester manglet: `File.lesAltNå` var deklarert i `std/`, men hadde ingen kode. Kontrakt 0.3 fikk `file_size_now` og `file_read_now`, og D34 fastsetter at en `blocking fn` gir feil som `-status` (samme koder som `resume`), så `VertsFeil` blir identisk for asynkrone og blokkerende kall. Testen `services::blocking_file_read_in_a_service` leser en fil og får `finnesIkke` når den mangler, uten suspensjon.
- `just ci` feilet på fuzz: `parser_never_panics` fant en mutant som ga «invalid module: type mismatch: expected i32, found i64». Redusert til `struct P { weak var x: Int }` – `weak` ble lavert som peker (`Repr::Ptr`) uansett felttype, så et tall havnet i en pekerspalte. Typesjekken avviser nå `weak` på noe som ikke er en klasse eller en valgfri klasse (E1131, `tests/check/err/weak_on_number.varde`). Første forsøk brukte E1126, som alt var i bruk; `messages::tests::codes_are_unique…` fanget det.
- Benchmark for vertsgrensen (`bench::ui_redraws_and_service_messages`): 5 000 trykk med full omtegning på 6,7 ms (752 000/s) og 1 000 tjenestemeldinger på 12,6 ms (79 000/s). Første versjon brukte 5 000 meldinger og brukte opp drivstoffbudsjettet til mock-verten (100 M per instans); 1 000 er nok til å måle og holder seg innenfor.
- `just ci` grønn: 44 testsuitter, 170 tester (6 ignorert: benchmarkene og million-primtallene tas av `just ci`), fuzz med 300 000 mutasjoner, `no_std`-bygg for begge arkitekturer.
- Rapport `docs/reports/v5.md`: karakter 5 på alt utenom oppgave 8 (avbrytelse av oppgaver, utsatt til V6 etter D35).
- Merknad til neste runde: `--enhet` er ikke et flagg; `varde build` bruker `--unit`. Norske alias for flagg finnes ikke.

## 2026-11-15 – V6 Egen WASM-motor (del 1)
- Ny krate `varde-wasm`: `no_std` + `alloc`, ingen avhengigheter, bygger for `x86_64-unknown-none` og `aarch64-unknown-none` (lagt inn i `just nostd`). Dekoderen (D36, D37) leser magi, versjon, alle seksjoner (type, import, func, table, memory, global, export, start, element, code, data, data count) og hele MVP-instruksjonssettet pluss fortegnsutvidelse, `trunc_sat` og bulk-minne. Navn og datasegmenter lånes fra inndataene; hver feil bærer absolutt byte-posisjon.
- Tre feil underveis, alle funnet av testene: (1) versjonsfeltet ble lest som LEB128, men det er fire rå byte, så alle seksjoner ble forskjøvet med tre; (2) hver del-leser startet på 0, så feil i en seksjon pekte på byte 0 – leserne bærer nå en absolutt base; (3) fortegnssjekken i LEB128 brukte en maske som tok med fortsettelsesbiten, så fem-bytes negative tall (`-1` = `ff ff ff ff 7f`) ble avvist.
- Tester i `crates/varde-wasm/tests/decode.rs`: hello world (import `tindr.log_write`, `memory` og `main` eksportert), alle 50+ kjøretestene, alle hovedeksemplene, ugyldige moduler med riktig `ErrorKind`, alle prefikser av en modul, 20 000 mutasjoner og 20 000 tilfeldige bytelister – ingen krasj, og alt som dekodes har like mange funksjoner som kropper.
- `just check` grønn med den nye kraten; milepælens oppgave 1 og 2 er krysset av.

## 2026-11-15 – V6 Validator (del 2)
- `crates/varde-wasm/src/validate.rs`: modulnivå (typeindekser i import og func, eksportindekser, startfunksjonens signatur, globale initialverdier som konstante uttrykk, element-/datasegmenter og deres i32-offset) og funksjonsnivå med spesifikasjonens algoritme: operandstakk av typer, kontrollrammer med høyde og resultattyper, og `unreachable`-polymorfi der alt godtas over rammens høyde. `br`/`br_if`/`br_table`/`return` sjekkes mot rammenes resultattyper (løkker mot tom parameterliste), `if` uten `else` avvises når den gir en verdi, `call_indirect` krever tabell og type, `global.set` krever `var`, og minneinstruksjoner krever minne. Feil bærer funksjonsnummer og instruksjonsindeks (`At`).
- Numeriske operasjoner fikk en signaturtabell for hele 0x45–0xC4 (pluss `trunc_sat`), så validatoren ikke trenger 128 egne armer.
- Tester i `crates/varde-wasm/tests/validate.rs`: en liten modulbygger lager de klassiske ugyldige modulene (feil resultattype, `i32.add` på `i64`, stack under flyt, ukjent lokale/label/funksjon/type, verdi igjen på stacken, `if` uten `else`, `br_table` med ulike typer, `else` uten `if`, skriving til uforanderlig global, `memory.size` uten minne) og gyldige grensetilfeller (`unreachable` som eneste kropp, `if`/`else` med resultat, kall mellom funksjoner). I tillegg valideres alle modulene kompilatoren lager: kjøretestene, hovedeksemplene og enhetene fra eksempel 01, 13, 15, 16 og 17 (75+ moduler) – det fant ingen feil i kodegenereringen.
- Rekkefølge: oppgave 3 (offisielt `.wast`-korpus) er hoppet over foreløpig, fordi validatoren kunne testes mot kompilatorens egne moduler med en gang. Korpuset tas etter tolken, som det også trenger.

## 2026-11-15 – V6 Tolk
- `crates/varde-wasm/src/interp.rs`: `Value` (floats som bitmønster, så NaN overlever), `Trap` (13 grunner, alle uten `panic`), `Memory` (les/skriv med grenser, `grow`), `Host`-trait og `Instance` med lasting, eksportoppslag, `invoke`, drivstoff og felle-posisjon (`last_position`, `call_stack`).
- Kjøring uten vertsrekursjon: egen `frames`-stakk og `ctrl`-stakk; `block`/`loop`/`if` får forhåndsberegnede hoppmål (`compile`), `br` flytter resultatverdiene til riktig ramme, `loop` hopper til kroppens start, `return` og `br` til funksjonsrammen går gjennom `return_from_func`.
- Numerikk: alle 0x45–0xC4 med spesifikasjonens semantikk (maskerte skift, `rotate`, deling med felle på null og MIN/-1, `min`/`max` med NaN og -0, `copysign`, konverteringer med og uten metning). `core` mangler `floor`/`ceil`/`trunc`/`round_ties_even`/`sqrt`, så de er implementert i kraten: trunkering via heltallskast, avrunding fra brøkdelen, `sqrt` med Newtons metode (seks steg).
- Minne: `i32.load`/`store` i alle bredder og fortegn, `memory.size`/`grow`, `memory.copy` (overlappende) og `memory.fill`; alle med grensekontroll og `OutOfBounds`.
- Tester i `crates/varde-wasm/tests/interp.rs`: alle 49 `tests/run`-programmer kompileres, lastes og kjøres med en vert som skriver `log_write` til loggen, og loggen sammenlignes med `.expected` – 49/49 like. I tillegg felle på deling på null og drivstoff som stopper en endeløs løkke. Dekodertesten `bulk_memory_immediates_are_consumed` låser funnet under.
- To feil funnet av testene: (1) `return` poppet innerste kontrollramme i stedet for funksjonsrammen, så alle programmer med `return` inne i en blokk feilet; (2) dekoderen leste `memory.copy`/`memory.fill` uten å spise de reserverte null-bytene, så hver kopiering etterfulgt av to `unreachable` – det ga «trap: unreachable» i nesten hele korpuset. Begge er rettet i kilden, ikke i testene.
- Gjenstår i milepælen: felle-testene (oppgave 6), vertskoblingen (7–9), fjerning av `wasmi` (10), fuzz (11), benchmark (12) og rapporten (13). Oppgave 3 (det offisielle `.wast`-korpuset) tas etter vertskoblingen; tolken er nå klar for den.

## 2026-11-15 – V6 Vertsgrensen, del 1 (oppgave 8)
- `varde-host-mock`: `run`, `run_with_fuel` og `run_logged` bruker nå `varde-wasm` for programmer med `fn main` i stedet for `wasmi`. En liten `MainHost` gir bare `log_write` og beholder de samme meldingene («log_write: handle 2 is not a log handle», «log_write: text is outside memory»); etter `main` kalles `varde_live` for lekkasjetallet. Ugyldige moduler gir «invalid module: …», feller gir «trap: …», og loggen før en felle returneres som før.
- Validatorfeil funnet av `optimize::every_run_test_behaves_the_same_optimised`: kode etter `return` er utilgjengelig, men `pop` godtok bare `i32` som «hva som helst», så en `br` som trengte `i64` ble avvist i funksjonen `mellom#35` i `fuzz_finds.varde`. Rettet ved at `pop` tar imot den forventede typen når rammen er utilgjengelig; `unreachable_code_is_polymorphic` har fått et slikt tilfelle (`i32.const; return; br 0`) som regresjonstest.
- Grønne på egen motor: `run_tests` (49 programmer), `leaks`, `host` (ukjent håndtak, tekst utenfor minnet, enorm lengde, søppel, endeløs rekursjon), `traps` (21 programmer som skal felle og 6 som ikke skal), `runtime`, `optimize`, `cli` og `examples`.
- Apper og tjenester går fortsatt på `wasmi` (`host.rs`) til oppgave 9; `wasmi` fjernes fra avhengighetene i oppgave 10.

## 2026-11-15 – V6 Fellesuiten (oppgave 6)
- `crates/varde-wasm/tests/common/mod.rs`: én liten modulbygger (typer, funksjoner med kropper, globale, minne, tabell med og uten elementsegment, eksport av `main`) som validator- og tolktestene kan bruke. Den fant tre feil i seg selv underveis (eksportnavnets lengde, tabellseksjonens antall og en tabell uten elementer), alle rettet.
- `crates/varde-wasm/tests/traps.rs`: sju feller, hver med en håndbygd modul og en eksakt forventet `Trap`: `i32.load` på siste byte av siden (`OutOfBounds`), deling på null (`DivideByZero`), `i32.MIN / -1` (`IntegerOverflow`), `unreachable` (`Unreachable`), `call_indirect` med feil type (`IndirectTypeMismatch`), null element (`UninitializedElement`), indeks utenfor tabellen (`InvalidTableIndex`) og endeløs rekursjon (`CallStackExhausted`). Ingen av dem panikker.
- Med oppgave 6 og 8 er kjernen i V6 prøvd: dekoder, validator og tolk kjører alle Varde-programmene, og alle kjente kjørefeil ender som feller med riktig årsak.

## 2026-11-15 – V6 Fuzz og benchmark (oppgave 11–12)
- `crates/varde-wasm/tests/fuzz.rs`: deterministisk xorshift-fuzz av validator og tolk. Ti programmer fra `tests/run` muteres 300 ganger hver (bitflipp, vilkårlig byte, trunkering), og hver mutant går gjennom dekoder og validator med 200 000 drivstoff; de som validerer, kjøres. Ingen `panic`; 6,7 s for hele runden i debug. En mutant som endrer minnet kan oppføre seg ulikt i to kjøringer, så fuzzeren sammenligner ikke kjøringer – det er ikke en egenskap modulen har. Egen test beviser at drivstoff stopper en endeløs løkke.
- `bench::engine_against_wasmi` (i `crates/varde-cli/tests/bench.rs`, `just bench`): alle 49 kjøretester, samme arbeid på begge sider (dekod, valider, instansier, kjør). Først sammenlignes logg og lekkasjetall – helt like for begge motorer. Så tiden, release, tre runder: **varde-wasm 26,04 ms, wasmi 10,88 ms, altså 2,39x**. Det er en førstegangstolker mot en moden motor; AOT-kravet (innen 2x Rust) hører til V7. `wasmi` er nå bare dev-avhengighet i `varde-cli` for denne målingen og forsvinner i oppgave 10.

## 2026-11-15 – V6 Vertsgrensen, del 2 (oppgave 9)
- `crates/varde-host-mock/src/host.rs` kjører nå apper og tjenester på `varde-wasm` i stedet for `wasmi`. Alle 23 vertsfunksjonene i kontrakt 0.3 er `match`-armer i `dispatch`: logg, UI-treet, klokke (både `async` og `blocking`), filer og kataloger, nett, responser og Gates, med de samme håndtakssjekkene og feiltekstene som før («handle 2 is not a log handle», «handle 5 is a Files, not a Clock», «text is outside memory»). `State` implementerer `Host`; `Ctx { state, mem }` gir armerne tilgang til både appens tilstand og minnet.
- `App` eier `Instance<'static>`: mocken holder modulbyttene i minnet med `Box::leak` (bare testverten, ført i `docs/STUBS.md`), fordi dekoderen med vilje låner inndataene (D36). All kall skjer gjennom `Instance::invoke`: `start`, `ui_event`, `alloc`, `resume`, `gate_message` og `varde_live`.
- Én ekte feil funnet av `services::one_message_at_a_time`: `advance_services` tok `World` ut av tjenestens `State` mens den kjørte (en arv fra da verdensreferansen var et eget felt i `App`), så `gate_reply` slo opp i en tom verden, tjenesten krasjet og klienten fikk status 7. Rettet ved å dele opp i `advance` (verden først) og `advance_own` (egen klokke og egne ventende kall); tjenesten beholder verden hele tiden.
- Grønne på egen motor: `ui`, `host_examples`, `capabilities`, `services`, `blocking`, `run_tests`, `leaks`, `traps`, `optimize`, `runtime`, `host`, `cli` og `examples` – til sammen 62 tester, inkludert UI-trykk, tekstfelt, avkrysning, filer, nett, Gates, tjenestekrasj med automatisk omstart og «én melding om gangen».

## 2026-11-15 – V6 `wasmi` ut (oppgave 10)
- `wasmi` er fjernet fra workspace-`Cargo.toml`, profileringsblokkene, `varde-host-mock`, `varde-cli`s dev-avhengigheter og testkoden; `Cargo.lock` er pruned ved bygg. `docs/third-party.md` sier nå at repoet ikke har tredjepartsavhengigheter, og `docs/STUBS.md` har ikke lenger raden om at `wasmi` kjører testene.
- Benchmarken fra oppgave 12 (`bench::engine_against_wasmi`) er slettet sammen med `wasmi`-avhengigheten; tallene er førte i journalen (26,04 ms mot 10,88 ms for 49 programmer × 3, altså 2,39x) og skal i `docs/reports/v6.md`. Kompileringstids-benchmarkene i samme fil står.
- Etter fjerningen er hele testsuiten (kjøre-, lekkasje-, felle-, UI-, tjeneste- og vertsgrensetestene) grønn uten en eneste tredjepartsavhengighet – V6s hovedkrav fra roadmapen er dermed oppfylt: alle Varde-tester kjører på vår egen motor.

## 2026-11-15 – V6 oppgave 5 og 7 krysset av
- Oppgave 5 (tolken) var ferdig og testet da den ble skrevet, men avkryssingen ble glemt: alle numeriske operasjoner 0x45–0xC4, minne, globale, kall, kontrollflyt, `memory.copy`/`fill` og drivstoff, bevist av 49/49 kjøretester, felle-suiten og fuzzeren.
- Oppgave 7 (vertsgrensen i motoren) er også ferdig: `Host`-trait, minne, `alloc`, `resume`, `ui_event` og `gate_message` går gjennom `Instance::invoke`, og `varde-rt`-layoutet (data ved `DATA_BASE`, heap-globalt, `varde_live`) virker for programmer, apper og tjenester – bevist av kjøre-, lekkasje-, UI- og tjenestetestene på egen motor.
- Dermed står bare oppgave 3 (det offisielle `.wast`-korpuset) og 13 (rapporten) igjen i V6.

## 2026-11-15 – V6 Spec-korpus, binærformen (oppgave 3, del 1)
- `crates/varde-wasm/tests/spec.rs`: egen `.wast`-leser uten tredjepart – linje- og blokkkommentarer (nested), strenger med `\xx`-bytes, `\n`/`\t`/`\r`/`\\`/`\"` og `\u{...}`, atomer og S-uttrykk. Den leser `(module binary "…")`, `assert_malformed` og `assert_invalid`, og teller tekstmoduler og andre direktiver som hoppet over.
- Korpuset i `tests/spec/` er hentet fra `WebAssembly/spec/test/core` (`main`, 2026-11-15, Apache-2.0): `binary.wast`, `custom.wast`, `utf8-custom-section-id.wast`, `utf8-import-field.wast`, `utf8-import-module.wast`, `utf8-invalid-encoding.wast`, med `LICENSE.spec`. Ført i `docs/third-party.md` som data, ikke kode.
- Resultat: **644 `assert_malformed` kjøres og avvises**, 21 binærmoduler validerer, 0 feil. Tre saker (to moduler med element-flagg 5 og én `assert_invalid` med `v128`) er utenfor MVP og telles som hoppet over med begrunnelse. 183 `(module quote …)`-saker venter på WAT-leseren.
- Leseren fant en ekte dekoderfeil: to seksjoner med samme id ble godtatt, fordi rekkefølgesjekken bare var `id < last`. Spec krever at hver id forekommer én gang (custom unntatt), så sjekken er nå `id <= last`; alle tolv «duplikatseksjon»-sakene i `binary.wast` avvises.
- Oppgave 3 er ikke ferdig: `assert_return`/`assert_trap` og `assert_invalid` med tekstmoduler krever en WAT-assembler, som er neste steg.

## 2026-11-15 – V6 Spec-korpuset i tekstformat (oppgave 3 ferdig)
- `.wast`-leseren er flyttet til `crates/varde-wasm/tests/support/wast.rs`, og `tests/support/wat.rs` er en egen WAT-assembler: den leser moduler med typer, funksjoner (navn, `(type $t)`, parametre, resultater, lokale), minne, globale, data, eksport og start, og koder hele MVP-instruksjonssettet i foldet og flat form, med `offset=`/`align=`, etikettdybder, `br_table` og flyttall i desimal-, hex-, `inf`- og `nan:0x…`-form (egen avrunding til nærmeste partall).
- Korpuset er utvidet til 38 filer fra `WebAssembly/spec/test/core` (Apache-2.0, ført i `docs/third-party.md`): `i32`, `i64`, `f32`, `f64`, `conversions`, `int_exprs`, kontrollflyt (`block`, `loop`, `if`, `br*`, `call`, `func`, `return`, `switch`), lokale, `nop`, `select`, `drop`-løse feller, minne (`memory`, `memory_size`, `memory_grow`, `load`, `store`, `address`, `align`, `endianness`) med mer.
- Resultat: **646 `assert_malformed` avvises, 800 `assert_invalid` avvises, 99 moduler lastes, 6870 `assert_return` og 157 `assert_trap` gir riktig svar, 0 feil.** 1676 saker hoppes over, alle ført i `docs/STUBS.md`: import/tabell/element (29), referansetyper/SIMD (71), flerverdi-blokker (blokktype som typeindeks), `module quote` (183 i `utf8-invalid-encoding.wast`) og enkelte konstruksjoner assembleren ikke leser.
- Motoren hadde fem feil som korpuset fant, alle rettet med test:
  1. memarg-flagg med bit over bit 5 ble godtatt; nå `BadMemArgFlags` (malformed), som `align.wast` krever.
  2. Justering større enn naturlig justering ble godtatt; nå `AlignmentTooLarge` i validatoren. `align.wast` har 41 slike `assert_invalid`.
  3. Minnegrenser over 65536 sider, og min > max, ble godtatt; nå `BadMemoryLimits`. Fant 9 saker i `memory.wast`.
  4. `sqrt` med Newton bommet på siste bit i både `f32` og `f64`; nå eksakt heltallsrot av significanden med én avrunding til nærmeste partall (`f32`/`f64.wast`).
  5. `trunc`/`ceil`/`floor` mistet fortegnet på null (`-0.5` ga `+0`), og `trunc` av NaN ga «integer overflow»; nå `-0` og `Trap::InvalidConversion` med teksten «invalid conversion to integer».
- Assemblerfeil rettet underveis, alle funnet ved å kjøre korpuset: funksjonskroppens størrelsesfelt talte med sitt eget lengdeprefiks (dekoderen leste feil), undernormale flyttall ble kodet som minste normale (førte til 200 feil i `f32`/`f64`), `(type $t)` må løses etter at alle felt er lest, og parametrene en type fører med seg må bli lokale 0..n (2 saker i `func.wast`).

## 2026-11-15 – V6 fullført og tagget
- `just ci` grønn: 52 testsuitter, fuzz med 300 000 mutasjoner, benchmarks, de langsomme testene og `no_std`-bygg for begge arkitekturer. Samme runde: spec-korpuset i tekstformat, 0 feil.
- `docs/reports/v6.md` skrevet med bevis og karakterer: 5 på alt utenom oppgave 3 (4: 1 676 korpussaker hoppes over fordi motoren er MVP) og oppgave 12 (4: tolken er 2,39x tregere enn wasmi, og fartsmålet hører til AOT i V7).
- V6 merget til `main` og tagget `v6`. Ny gren `v7` med plan i `docs/milestones/v7.md`: AOT for x86-64 og ARM64, sikkerhet (grensesjekk, stakk, fellesperre), spec-korpuset på AOT og benchmark innen 2x av Rust.
- Åpent for V7: `qemu-user` finnes ikke på denne Macen (D4). Beslutningen om hvordan den andre arkitekturen bevises skrives i `docs/decisions.md` før backendene skrives.

## 2026-11-15 – V7 oppgave 1: grunnblokker og virtuelle registre
- Ny krate `varde-aot`: `no_std` + `alloc`, ingen tredjepart, `just nostd` bygger den for `x86_64-unknown-none` og `aarch64-unknown-none`. Kraten avhenger bare av `varde-wasm` (vår egen dekoder).
- `lower(&Module)` gjør hver definert funksjon om til en kontrollflytgraf: grunnblokker med parametre, virtuelle registre og kanter som bærer verdiene (`Terminator::{Fall, Br, BrIf, BrTable, Return, Unreachable}`). Operandstakken finnes ikke etter laveringen. Blokker som ingen kant når kastes, og blokkene nummereres i opprettelsesrekkefølge, så en bakoverkant er en kant til en tidligere blokk.
- Alt Varde genererer dekkes: lokale (parametre er `params` i inngangsblokken, øvrige lokale nullstilles der), globale, minne med alle bredder, `memory.size`/`grow`/`copy`/`fill`, `select`, alle 128 numeriske opkoder og `trunc_sat`, kall og `call_indirect` – også kall med flere resultater (tupler), som Varde bruker. `br_table`, `if`/`else`, `block`, `loop`, `return` og `unreachable` blir kanter; kode etter en ubetinget kant havner i en blokk som kastes.
- Tester: `every_run_test_lowers_to_blocks` (hvert program i `tests/run`; hver kant treffer en blokk og har like mange argumenter som målblokken har parametre, og `Return` har funksjonens resultater), `control_flow_becomes_a_cfg` (bakoverkant og `BrIf`) og `entry_block_takes_the_parameters`. `just check`, clippy uten advarsler og `just nostd` er grønne.
- To feller underveis: Varde kaller runtime-hjelpere som også har én parameter, så testen som skulle finne `tel` plukket feil funksjon – den leter nå etter en hvilken som helst funksjon med bakoverkant. Og kall kan ha flere resultater, så `Inst` har `dst: Vec<Reg>` med `dst_ty: Vec<ValType>` i stedet for ett mål.
- D41 skrevet: x86-64 bevises med vår egen emulator i testkoden pluss byte-tester, fordi qemu ikke finnes og ikke skal installeres uoppfordret.

## 2026-11-15 – V7 oppgave 2: registerfordeling og rammelayout
- `varde-aot/src/regalloc.rs`: `allocate(&Function) -> Allocation`. Liveness regnes baklengs over CFG-en til den er stabil, med *oppover eksponerte* bruk per blokk – teller vi alle bruk, blir hver verdi levende tilbake til inngangsblokken og alt spilles (første forsøk spilte 54 registre i en liten funksjon; etter rettelsen 0).
- Intervallene utvides konservativt over blokkanter, og en lineær skanning gir hver verdi en fysisk register eller en spillplass. Er filen full, gir intervallet som slutter sist fra seg registeret; ellers går det nye intervallet til rammen. Rammen er 8-byte spillplasser rundet opp til 16 byte (D42).
- Tester i `tests/alloc.rs`: `every_run_function_allocates` (alle programmer i `tests/run`; hver verdi ligger nøyaktig ett sted, rammen er 16-byte-justert, og to overlappende intervaller av samme klasse deler aldri register), `more_live_values_than_registers_spill` (40 verdier som alle er levende samtidig → minst én spillplass), `small_functions_do_not_spill` og `spilled_values_get_distinct_slots`. Alle 7 testene i kraten er grønne, og `just check`, clippy og `just nostd` er grønne.

## 2026-11-15 – V7 oppgave 3: x86-64-koderen (heltall)
- `crates/varde-aot/src/x86_64.rs`: én tekstseksjon for hele programmet, rel32-kall som lappes når alle funksjoner har en adresse, og en assembler med labels og fikser. Kallkonvensjonen er vår egen (D43): argumenter på stakken, resultater i `rax`/`rdx`/`rcx`/`rsi`/`rdi`/`r8`, alle allokerbare registre callee-saved, instanspeker i `r15`.
- Dekket: konstanter, `copy`, alle heltallsopkoder (regning, skift, rotasjon, sammenligning, `div`/`rem`, `i32.wrap_i64`, `i64.extend_i32_s/u`), `select`, globale, all kontrollflyt og kall mellom definerte funksjoner. Blokkparametre og resultater flyttes via stakken, så parallelle flyttinger aldri kan sykle.
- Registerfordelingen fikk ni allokerbare heltallsregistre (D42 oppdatert), fordi `rax`, `rcx`, `rdx` og `r11` brukes som skrap og `r15` holder instansen.
- Tester: seks byte-tester i modulen (`encodes_a_prologue_and_epilogue`, `encodes_mov_immediate`, `encodes_register_arithmetic`, `encodes_a_comparison`, `resolves_a_label_fixup`, `a_memory_operand_uses_a_sib_byte_for_rsp`) og fire i `tests/x86.rs` på håndbygd IR (konstant + addisjon, forgrening, kall med rel32-lapping, rammepeker). Alle 17 testene i kraten er grønne, og `just check`, clippy og `just nostd` er grønne.
- Ikke ferdig: Varde sitt eget utdata drar inn kjøretidshjelpere som bruker minnet, så `compile` avviser hele programmer til oppgave 4. Flyttall, `clz`/`ctz`/`popcnt`, `call_indirect` og vertskall står i `docs/STUBS.md`. Semantisk bevis kommer med emulatoren i oppgave 6; derfor er oppgave 3 ikke krysset av.

## 2026-11-15 – V7 oppgave 3 ferdig: x86-64-emulatoren beviste koderen
- `crates/varde-aot/tests/emu.rs`: en egen x86-64-emulator for det koderen sender ut (D41). Den leser bytes selv, har eget minne for stakken og en instanstabell for `r15`, og nekter alt den ikke kjenner. `run(&code, func, args, instance)` kjører en funksjon og returnerer første resultat.
- Seks semantiske tester: konstant + addisjon (`computes_42`), argumenter og multiplikasjon (`passes_arguments_and_multiplies`), betinget forgrening (`branches_to_the_larger_value`, tre tilfeller), kall mellom funksjoner (`calls_another_function`), tolv samtidige verdier som må spilles (`spilled_values_survive`, sum 0..11 = 66) og globale (`globals_live_in_the_instance`). Alle grønne.
- Emulatoren fant to ekte feil: `br`/`br_if` skrev blokkparametrene, men hoppet aldri til målblokken – kontrollen falt gjennom til neste blokk i rekkefølgen, så `max(3, 9)` ble feil. Og globale lå på `[r15+8]`, som nå er reservert for minnets størrelse; de ligger fra `[r15+16]` (instansord 0 = minnebase, 1 = størrelse i byte, 2 og utover = globale).
- Oppgave 3 er krysset av: konstanter, regning, sammenligning, lokale (parametre og ramme), globale, kontrollflyt og kall er kodet og bevist. Flyttall, minne, `clz`/`ctz`/`popcnt` og `call_indirect` står i `docs/STUBS.md` og kommer i oppgave 4 og senere.

## 2026-11-15 – V7 oppgave 4: minne med grensesjekk på x86-64
- Koderen sender nå ut alle `LoadOp` og `StoreOp` (alle bredder og fortegn), `memory.size` (størrelse >> 16), `memory.grow` (returnerer -1 til kjøretiden får en allokator), `memory.copy` og `memory.fill` som byte-løkker. Hver tilgang regner `r11 = minnebase + adresse + offset`, sjekker `r11 + bredde <= [r15+8]` og hopper til `ud2` når sjekken feiler – ingen tilgang kan lese eller skrive utenfor minnet.
- Emulatoren har fått lineært minne, `66`-prefiks (16-bits lagring), `movsx`/`movzx`/`movsxd`, `test`, `cmp reg, [mem]`, `inc`/`dec`, skift med immediat og 8-bits last/lagring. `run` tar nå også minnet og setter ord 1 i instansen (størrelsen i byte), som er det grensesjekken leser.
- Tester (11 i `tests/emu.rs`): ni rader med lagre/last for hver bredde og fortegn (`loads_and_stores_every_width`), fortegnsutvidelse fra kjent minne (`sign_extension_on_load_from_a_known_memory`), felle ved lesing og skriving utenfor minnet (`out_of_bounds_traps`), `fill` + `copy` + lesing av byte 47 (`memory_fill_and_copy_stay_inside`) og `memory.size`/`grow` (`memory_size_and_grow`). Alle 28 testene i kraten er grønne, og `just check`, clippy og `just nostd` er grønne.
- To feil underveis, begge i emulatoren: den satte aldri minnets størrelse, så hver grensesjekk felte; og den behandlet `[rax]` som en stackadresse, så `memory.copy`/`fill` skrev til stakken i stedet for minnet. Regelen er nå: `[rbp]`/`[rsp]` er rammen, `[r15]` er instansen, alt annet er lineært minne.
- Gjenstår før hele Varde-programmer kan kodes: flyttall (last/lagring og regning) og `call_indirect`; begge står i `docs/STUBS.md`.

## 2026-11-15 – V7 AOT (del 3): ARM64-backenden
- `crates/varde-aot/src/aarch64.rs` koder samme IR som x86-64: konstanter, heltallsregning, skift/rotasjon, sammenligning, `select`, globale, kontrollflyt, kall og minne med grensesjekk, i tillegg til `memory.size`, `memory.grow` (-1 uten allokator), `memory.copy` og `memory.fill`.
- Den genererte koden kjøres nativt i `tests/jit.rs`: `mmap` + `mprotect` + `sys_icache_invalidate` og en håndskrevet trampolin som legger argumentene på stakken og setter `x28` til instansen. 11 tester: konstanter, multiplikasjon, spilling, forgrening, kall, globale, alle minnebredder, `fill`/`copy` og en byte-test som viser at grensesjekken finnes.
- To ekte feil ble først synlige da koden kjørte på ekte maskinvare med en ekte minnepeker:
  1. Grensesjekken sammenlignet den absolutte adressen (base + indeks) med minnets størrelse. x86-64-emulatoren satte base 0, så feilen var usynlig der; med en ekte peker felte hver eneste tilgang. Nå sjekkes `indeks + offset + bredde <= størrelse`, og basen legges til etterpå – i begge backendene. Ny emulatortest `bounds_check_uses_the_offset_not_the_base` bruker base 1024 og krever både treff og felle.
  2. `cbz` la registerfeltet i `imm19`-feltet (Rt hører i bit 0–4). Løkka i `memory.fill`/`memory.copy` testet dermed `x0` i stedet for lengden, så resultatet avhang av søppel i `x0`.
- Lærdom: en emulator som bare bruker trygge standardverdier (base 0, nullstilte registre) kan skjule ekte feil. Begge feilene ble funnet av den native kjøringen, ikke av emulatoren.
- 40 tester i `varde-aot` grønne (6 lib, 3 aot, 4 alloc, 4 x86-byte, 12 emulator, 11 ARM64). `just check`, clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 4): fellesperre og stakkgrense
- Trap-kontrakten (D46): i stedet for `ud2`/`brk #0` skriver hver felle en kode i instansord 3 og hopper til funksjonens trap-stub, som gjenoppretter rammen og returnerer. Hvert kallssted leser ordet og hopper til sin egen stub, så fella forplanter seg utover som en retur; verten leser koden etter det ytterste kallet. Emulatoren gjør det samme og returnerer `Err("trap N")`.
- Kodene: 1 minne utenfor grensene, 2 `unreachable`, 3 divisjon på null, 4 heltallsoverløp, 5 stakken er brukt opp.
- Instansord 2 er stakkgrensen (0 = ingen grense). Prologen sammenligner `rsp`/`sp` med den, så løpsk rekursjon feller kontrollert; testen kaller en funksjon som kaller seg selv og krever kode 5.
- Divisjon sjekkes eksplisitt: x86-64 `idiv` feller ellers med `#DE`, og ARM64 returnerer 0 eller `INT_MIN` uten å felle, mens spesifikasjonen krever felle i begge tilfeller.
- Feil funnet av testene: `ctx.read` returnerer verdens hjemregister, ikke skrapregisteret, så den første divisjonssjekken sammenlignet `r11`/`x12` i stedet for divisor. Rettet i begge backendene.
- `ud2`- og `brk`-metodene er slettet, og `GLOBALS` er flyttet til ord 4 (byte 32) i begge backender. 47 tester grønne (6 lib, 3 aot, 4 alloc, 16 emulator, 14 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 5): fuzz av koderen
- Oppgave 6 er ferdig: grensesjekk, stakkgrense, fellesperre og fuzz.
- `fuzz_mutants_never_crash_the_generated_code` (i `tests/emu.rs`) muterer modulbytes med xorshift64* (bitflipp, overskriving, avkorting), dekoder, validerer, senker til IR og koder for begge arkitekturer. Det som kommer gjennom, kjøres i emulatoren med stakkgrense satt; svaret må være en verdi, en felle eller «brukte opp stegene» – aldri en panikk, en ukjent opcode eller en tur utenfor stakken.
- Fire seeds à 200 mutanter: 17 kom gjennom validering og koding, 15 returnerte, 2 felte. `module_seeds_compile_and_run` viser at seed-modulene selv er gyldige og kjører, så fuzzeren måler koderen og ikke bare egne dårlige bytes.
- Seed-modulene bygges direkte i byte-format i testen (leb128-hjelpere): løkke med `br_if`, rekursjon med `if`/`else`, globale, minne, `memory.fill`/`copy`, divisjon, `select`, rotasjon og 64-bits skift.
- Viktig funn: *alle* Varde-moduler inneholder `call_indirect` (runtime-hjelperne bruker den), så ingen ekte Varde-kilde kan kodes for AOT ennå. Derfor er seedene håndbygde, og derfor må `call_indirect` og flyttall på plass før oppgave 7 kan kobles til.
- 49 tester i `varde-aot` grønne (6 lib, 3 aot, 4 alloc, 18 emulator, 14 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 6): call_indirect
- `call_indirect` kodes nå på begge arkitekturer (D47). Instansen fikk to ord til: 4 = adresse til kalltabellen, 5 = lengden, og hver oppføring er 16 byte (typeindeks og kodeadresse). Globale verdier starter dermed på ord 6 (byte 48).
- Koderen sjekker indeksen mot lengden (felle 6) og oppføringens typeindeks mot signaturen (felle 7) før den hopper til adressen (`call r11` / `blr x13`); en felle inne i den indirekte funksjonen forplanter seg gjennom `trap_check` som før.
- Emulatoren fikk `call r/m64` (FF /2), og JIT-hjelperen fikk `address_of(word)` slik at testen kan fylle tabellen med ekte adresser. `indirect_calls_are_checked` (emulator) og `indirect_calls_run_through_the_table` (ARM64 nativt) prøver treff, feil signatur og indeks utenfor tabellen.
- To feil funnet av testene:
  1. Den første ARM64-testen kalte kodeadresse 0, altså den kalde funksjonen i stedet for kalleren, og fikk 1 i stedet for 42. Testen ble snudd slik at kalleren ligger først.
  2. Epilogen på ARM64 leste de lagrede registrene ved `sp`, men en felle i et indirekte kall feller mens argumentene fortsatt ligger på stakken. Da ble `x29`/`x30` gjenopprettet fra feil plass og `ret` hoppet i ødelagt minne (SIGBUS). Epilogen gjør nå `sub sp, x29, #total` først. Feilen har vært der siden fellesperren kom, men ble ikke synlig før noe felte med argumenter på stakken.
- 51 tester i `varde-aot` grønne (6 lib, 3 aot, 4 alloc, 19 emulator, 15 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 7): instanslayout for kjøretiden
- Ny `crates/varde-aot/src/runtime.rs` (D48): `layout()` fyller instansen fra en validert modul – minnebase og -størrelse, globale initialverdier, tabelladresse og -lengde – kopierer data-segmentene inn i minnet og bygger kalltabellen fra element-segmentene med absolutte kodeadresser. Verten oppgir minne- og kodeadresse, så `no_std`-kraten slipper å kjenne `mmap`.
- Dette er første halvdel av oppgave 7: tabellen for `call_indirect` fylles nå fra modulen i stedet for av testen, og globale verdier får sine initialverdier fra modulen.
- Bevis: `the_runtime_lays_out_the_instance_and_table` (ARM64 nativt) dekoder en håndbygd modul med tabell, element-segment, data-segment og global, koder den, lar `layout` fylle instansen og kjører funksjon 1 gjennom tabellen: 65 fra data-segmentet pluss 7 fra globalen = 72. Testen sjekker også at data-byten og tabelloppføringen (type, adresse) er riktige.
- `Jit` fikk `call_at(word, …)` slik at en test kan starte i en vilkårlig funksjon; trampolinen tar måladressen som parameter.
- 53 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 19 emulator, 16 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 8): f64 på ARM64
- Flyttall på ARM64 (D49): egen registerfil (`d6`–`d19`), konstanter, `f64`-regning (`add`, `sub`, `mul`, `div`, `min`, `max`), `abs`, `neg`, `sqrt`, sammenligning, last/lagring i minnet, globale verdier, blokkparametre, argumenter og resultater over kall.
- `d0`–`d5` er reservert for resultater: epilogen gjenoppretter de lagrede registrene etter at resultatene er skrevet, så en allokerbar `d0` ville blitt overskrevet. Det var nettopp feilen testen `floats_travel_through_memory_and_calls` fant (fikk 1 i stedet for 2).
- `f64.lt` og `f64.le` sammenlignes med operandene byttet om, så `GT`/`GE` er falske for NaN; `an_unordered_comparison_is_false` krever at `lt`, `le` og `gt` er falske og `ne` sann for NaN. To testfeil ble rettet underveis (et sammenligningsopkode med flyttallsresultat, og feil sum i NaN-sjekken) – koderen var riktig begge gangene.
- Testene dekker også minne rundt (`store`/`load` av 2.5), et kall som returnerer 6.25, og en `f64`-parameter som kommer fram gjennom trampolinen.
- `f32` og x86-64-flyttall avvises fortsatt eksplisitt med `Unsupported`.
- 57 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 19 emulator, 20 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 9): f64 på x86-64
- Flyttall på x86-64 (D50) med SSE: `movsd`, `addsd`/`subsd`/`mulsd`/`divsd`, `sqrtsd`, `andpd`/`xorpd` for `abs`/`neg`, `ucomisd` for sammenligningene, `min`/`max` som en liten grein (NaN gir NaN, og `orpd`/`andpd` velger riktig nullfortegn), og `movsd` for minne og globale.
- Ingen SSE-register allokeres: flyttall ligger i rammen og går gjennom `xmm14`/`xmm15`, så prolog og epilog er uendret. `regalloc` fikk `allocate_with(fun, ints, floats)`, og x86-64 ber om null flyttallregistre.
- Emulatoren dekker nå `movsd` (både veier), `addsd`/`subsd`/`mulsd`/`divsd`, `sqrtsd`, `andpd`/`orpd`/`xorpd`, `ucomisd` og `movq` mellom heltalls- og SSE-register. `ucomisd` lagrer CF/ZF/PF for seg, fordi heltallsflaggtuppelen ikke kan uttrykke «uordnet».
- To ekte feil underveis: `fcmp` ble nullet ved starten av hver instruksjon, så `setnp` etter `ucomisd` mistet paritetsflagget (nå nuller heltallsflaggskaperne det i stedet), og emulatoren manglet `0x5E`, så `divsd` ble kjørt som `maxsd`.
- 60 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 22 emulator, 20 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 10): kall av importerte funksjoner
- Importerte funksjoner kalles nå gjennom en tabell i instansord 6 (D51). Oppføringen er adressen til en vanlig C-funksjon med instansen som første argument, så verten slipper omslag. Hodet er sju ord, og globalene flyttet fra byte 48 til 56 – kontrakt 0.4 med linje i `docs/FOR-TINDR.md` og eget avsnitt i `docs/tindr-api.md`.
- Begge backendene koder det samme: argumentene via stakken (så et argumentregister ikke ødelegger en verdi som ennå ikke er lest), instansen i `rdi`/`x0`, resultatet i `rax`/`x0`.
- Emulatoren kaller ekte Rust-funksjoner: en `call` til en adresse i vertsområdet slår opp i en tabell med lukninger (`run_with_hosts`) i stedet for å hoppe.
- To feil: `call r/m64` ble kodet uten REX.W, så emulatoren kuttet en 64-bits adresse til 32 biter og hoppet til 0 (ga stakkoverløp i testen), og en test hadde globalene hardkodet på ord 6 og 7.
- 62 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 23 emulator, 21 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-15 – V7 AOT (del 11): `memory.grow` med vekstkrok
- `memory.grow` kaller nå en krok i instansord 7 (D52, kontrakt 0.5): `extern "C" fn(instans, delta) -> u64` returnerer gammel størrelse i sider og oppdaterer ord 0 og 1. Er kroken null, blir resultatet -1.
- Hodet er åtte ord og globalene starter på byte 64. `varde_aot::runtime` har fått `GROW` og `HEADER = 8`.
- Emulatoren gir kroken `&mut Vec<u8>`, så den kan utvide minnet, og kopierer tilbake så mange byte som finnes etter kjøringen.
- Tester på begge arkitekturer: x86-64 vokser fra én til tre sider og ser det i `memory.size`; ARM64 reserverer fire sider, vokser til tre og skriver og leser 42 på adresse 70000, som bare er gyldig etter veksten. En egen test krever -1 når kroken mangler.
- 65 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 25 emulator, 22 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.

## 2026-11-16 – V7 AOT (del 12): tallkonverteringer
- Konverteringene mellom heltall og `f64` er kodet på begge arkitekturer (D53): `i32.trunc_f64_s/u`, `i64.trunc_f64_s/u`, `f64.convert_i32_s/u`, `f64.convert_i64_s/u` og `reinterpret` i begge retninger. `f32`-variantene avvises fortsatt med `Unsupported`, så `copysign` og `f32` står igjen i oppgave 7.
- Trunceringen sjekker NaN og området før den konverterer, fordi ARM64 `fcvt*` metter og x86 `cvttsd2si` gir «indefinite» der spesifikasjonen krever felle (fellekode 4). Usignert `i64` konverteres i to steg over 2^63, og usignert 64-bits til `f64` går via `(x >> 1) | (x & 1)` og dobling.
- Tre ekte feil, alle funnet av de nye testene:
  1. Sjekkene hoppet rett til den felles utgangsetiketten. Den er en bar epilog; trap-koden skrives av `trap(...)` *på stedet*, så hoppet gikk forbi lagringen og NaN ble konvertert til 0 uten felle på begge arkitekturer. Hver sjekk hopper nå over sin egen `trap`-sekvens.
  2. `i64.trunc_f64_u` brukte `cmp rax, 0` + `jae` for å skille verdier over 2^63. Sammenligning med null setter aldri carry, så greinen ble alltid tatt og -1 ble konvertert fortegnsbestemt. Nå `jns`, og emulatoren fikk JS/JNS.
  3. `u64 → f64` skiftet med utvidelse 4 i gruppe 2, som er `shl` og ikke `shr`. -1 ble derfor -2.0; utvidelse 5 gir 2^64.
- Bevis: `integers_and_doubles_convert` og `an_out_of_range_truncation_traps` kjører ti konverteringer og seks felle-tilfeller på begge arkitekturer (x86-64 i emulatoren, ARM64 nativt). Testene sammenligner resultatet med en likeverdig konstant og krever fellekode 4 for NaN, 2^31, -1, 2^32, 2^63 og 2^64.
- `api/*.vapi` hadde fortsatt `contract 0.3` i hodet, så `all_api_files_parse` i `varde-cli` feilet mot `CONTRACT_VERSION` 0.5. Alle åtte er bumpet; det var den eneste røde testen i `just check`.
- 69 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 27 emulator, 24 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.
- Hele `just ci` er grønn (exit 0): `cargo fmt --check`, clippy for hele arbeidsområdet med `-D warnings`, `varde fmt --check` på alle eksempler og testprogrammer, 59 testbinærer, `nostd`-bygg for begge mål, fuzz-røyktest og benchmarkene, og de trege vertstestene. Fuzz: 300 000 input per mål (fuzz: 51 716 parset, 13 537 kompilert, 286 463 avvist; fmt: 51 570 formatert; vapi: 39 024 godtatt; vertsgrensen: 3 000 runder, 2 377 modulfeller, ingen krasj). Benchmark: 100 555 linjer parset på 80,55 ms, 100 002 linjer kompilert til WASM på 321 ms.

## 2026-11-16 – V7 AOT (del 13): enkelpresisjon og `copysign`
- `f32` er kodet på begge arkitekturer (D54): konstanter, `abs`/`neg`/`sqrt`, `add`/`sub`/`mul`/`div`/`min`/`max`, de seks sammenligningene, 4-byte last og lagring, og `f32` som parameter, resultat, blokkparameter og global verdi. Verdiene bor i de samme 8-byte hjemmene som `f64`; på ARM64 brukes `s`-visningen av de allokerte `d`-registrene, på x86-64 `movss` gjennom rammen og skrapregistrene.
- `copysign` er kodet for begge bredder (0x98 og 0xA6) som bitarbeid: størrelsen til første operand og fortegnet til andre settes sammen i heltallsregistre.
- To feil underveis, begge funnet av testene: normaliseringen av opkoder la 14 til også for sammenligningene (`0x63 + 14 = 0x71`), så alle `f64`-operasjoner ble avvist – rettet ved å matche intervallene hver for seg. Og emulatorens `movss` register-til-register leste `read_bytes`, som peker på heltallsregisterfilen, så `f32.min` kopierte søppel: `min(3,2)` ble verken 2 eller 3, mens `max` virket fordi den greinen ikke kopierer. Funnet ved å dumpe genererte byte og så isolere operasjonen i en egen test.
- Nye tester: `single_precision_floats_run` ((3.5 + 1.0) * 2.0 - 4.0 = 1.0 og 7/3 mot Rust sin avrunding), `single_precision_unary_min_max_and_copysign` (abs, neg, min, max, sqrt og begge `copysign`-bredder) og `single_precision_floats_travel_through_memory` (lagre 2.5 og lese den tilbake). Alle tre kjører både nativt på ARM64 og i x86-64-emulatoren.
- 75 tester i `varde-aot` grønne (7 lib, 3 aot, 4 alloc, 30 emulator, 27 ARM64-JIT, 4 x86-byte); clippy `-D warnings` og `just nostd` grønne.
- Hele `just ci` er grønn (exit 0, 59 testbinærer): fmt, clippy for hele arbeidsområdet, `varde fmt --check`, alle tester, `nostd`-byggene, fuzz-røyktest og benchmarkene, og de trege vertstestene. Fuzz: 300 000 input per mål, ingen krasj (51 716 parset, 13 537 kompilert, 286 463 avvist; vapi: 39 024 godtatt). Benchmark: 100 555 linjer parset på 79,45 ms, 100 002 linjer kompilert til WASM på 301,67 ms, 5 000 UI-trykk på 45,60 ms.

## 2026-11-16 – V7 oppgave 7: kjøretidsdriveren

Skrev `crates/varde-aot/tests/run.rs`: for hver `tests/run/*.varde` kompileres kilden med `varde_cli::compile`, modulen dekodes og valideres, `lower` og `aarch64::compile` gir maskinkode, koden mappes med `mmap`/`mprotect` og kalles gjennom den samme trampolinen som `tests/jit.rs` bruker. Driveren eier minnet (reservert med plass til vekst, så basen aldri flytter seg), fyller instansen med `runtime::layout`, installerer `tindr.log_write` i vertskalltabellen og en vekstkrok i ord 7, og leser fellekoden etter kallet. `varde_live` kalles også, så objektlekkasjer telles som i tolken.

Første kjøring: 32 av 40 programmer ga samme logg som tolken. To feil:

1. `arithmetic.varde` panikk i `encode_float_num` fordi `ceil`/`floor`/`trunc`/`nearest` gikk i grenen for binære operasjoner. ARM64 koder dem nå med `frintp`, `frintm`, `frintz` og `frintn` for begge bredder (0x1E24C000, 0x1E254000, 0x1E25C000, 0x1E244000; dobbel med bit 22 satt).
2. `structural_eq.varde` feiler på `cannot lower: this conversion` – `f32.demote_f64`, som flyttallslitteraler trenger.

De åtte programmene med `call_indirect` (`classes`, `enums`, `closure_list`, `comptime_values`, `many_strings`, `cow_nested`, `throw_midway`, `throw_midway2`) feller med kode 6. Instrumenteringen skrev indeksen til instansord 7 før tabellsjekken og viste 776, 832, 1264 og 2344 – ikke tabellindekser, men verdier som ligner argumenter eller byteantall. Første forsøk skrev til byte 7 i stedet for 56 og ødela minnebasen; det kostet en runde før offsettene (`TRAP_SLOT` 24, `TABLE` 32, `TABLE_LEN` 40) ble lest riktig.

Driveren er committet, men testen er `#[ignore]`-merket til indeksfeilen er funnet: den skal bevise likhet, ikke nesten-likhet. Neste runde skriver ut lavet IR for et minimalt `call_indirect`-program og sammenligner med registerfordelingen. Funnene står i `docs/STUBS.md` og i milepælen.

## 2026-11-16 – V7 oppgave 7: indeksfeilen i `call_indirect`

Dumpet lavet IR for `tests/run`-programmene som felte. Mønsteret var tydelig: indeksen som nådde tabellsjekken var delelig med 8 og lå på 776, 832, 1264 — altså en wasm-peker, ikke en tabellindeks. IR-en forklarte det. For `fn(self: i32)` kom `Copy 0 -> 18`, `Copy 1 -> 19`, `CallIndirect src=[19, 18]`: reg 18 er `self` og reg 19 er feltet som skulle vært indeksen. Loweringen gjorde

    let mut args = self.pop_n(&fty.params);
    let index = self.pop(Some(ValType::I32)).0;

men i wasm ligger indeksen øverst, over argumentene. Rettelsen er å poppe indeksen først; tolken gjorde det riktig hele tiden, og JIT-testene hadde håndbygd IR med indeksen sist, så ingen av dem fanget feilen.

Deretter forsvant åtte fellekoder. Tre nye hull dukket opp og ble tettet på ARM64: `i32`/`i64.extend8_s`/`extend16_s`/`extend32_s` (`sxtb`/`sxth`/`sxtw`), `select` med flyttall (grein mellom to flyttallregistre), og `f32.demote_f64`/`f64.promote_f32` (`fcvt`). 38 av 40 programmer gir nå samme logg som tolken.

Igjen: `protocols.varde` feller `unreachable`, og `text_methods.varde` gir gale tall fra tallparsingen (linje 8: `1 1` der tolken gir `-17 5`). Begge står i `docs/STUBS.md` med utdataene side om side.

## 2026-11-16 – V7 oppgave 7 ferdig: `Return` speilvendte resultatene

De to siste programmene hang sammen. `text_methods` ga `Int("42") == 1` og `protocols` felta `unreachable` fordi modulen trodde minnet var tomt. Et minimalt program viste at alle tallparsinger ga 1, og at `Int("0")` ga nil.

`rt_parse_int` returnerer `(I64, I32)`: verdien og et ok-flagg. Kalleren fikk ok-flagget som verdi og verdien som flagg — altså speilvendt. I `Terminator::Return` på ARM64 ble resultatene lagt på stakken i rekkefølge (først til høyest adresse) og lest tilbake forfra, som gir siste resultat til `x0`. x86-64 gjorde det riktig med `for i in (0..len).rev()`, så feilen var bare på ARM64 og bare for kall med flere resultat. Rettelsen er `.rev()` i innlesningsløkka, med en kommentar om hvorfor.

`protocols` brukte den samme parsingen til å regne ut hvor mye minne den trengte; med speilvendt resultat ble `ok`-flagget brukt som størrelse, og modulen bad om 24 575 sider og gikk i sin egen `unreachable`-gren. Driveren reserverer nå 256 MiB `mmap` (kernel gir nullsider ved første berøring) i stedet for en `Vec`, så vekst ikke flytter basen.

Alle 40 kjøretestene gir nå samme logg gjennom AOT som i tolken, og testen er ikke lenger `#[ignore]`-merket. Igjen før oppgave 8: de samme opkodene på x86-64 og en x86-vei i driveren.

## 2026-11-16 – x86-64 tar igjen ARM64

x86-64 fikk de opkodene ARM64 alt hadde: `i32`/`i64.extend8_s`/`extend16_s`/`extend32_s` (`0F BE`/`0F BF`/`0x63`, som emulatoren alt leste), `f32.demote_f64` og `f64.promote_f32` (`cvtsd2ss`/`cvtss2sd`, `F2`/`F3 0F 5A`), `select` med flyttall (en grein i stedet for `cmov` gjennom heltallsregistrene) og `ceil`/`floor`/`trunc`/`nearest` med SSE4.1 `roundss`/`roundsd` (`66`/`F3 0F 3A 0A/0B` med modus 0–3).

Emulatoren lærte `0F 5A` (begge retninger) og `0F 3A` med `roundss`/`roundsd`; avrundingen bruker `f64::round_ties_even`, `floor`, `ceil` og `trunc`. Tre nye tester i `tests/emu.rs` beviser det: `sign_extensions_narrow_the_value`, `demote_and_promote_round_trip`, `select_picks_a_float_by_condition` og `the_rounding_modes_round_to_integral_values` — 34 tester i emulatoren, alle grønne.

Igjen før spec-korpuset: driveren kjører bare native ARM64-kode, så x86 må kjøres gjennom emulatoren for at korpuset skal kunne kjøres på begge arkitekturer.

## 2026-11-16 – x86-driveren, og hvor emulatoren stopper

Skrev `every_run_test_matches_the_interpreter_on_x86` i `tests/emu.rs`: hver `tests/run`-fil kompileres for x86-64, kalltabellen legges i en ekstra side i emulatorens minne (layout peker ellers på en vertspeker), vertskalltabellen og vekstkroken får adresser `HOST_BASE + i`, og `main` og `varde_live` kjøres gjennom `run_with_hosts`. Første forsøk felta fordi `instance[TABLE_BASE]` fortsatt var vertspekeren fra `layout`; etter at den ble pekt på minnesiden, kjørte alle programmene til ende.

Testen er `#[ignore]`-merket: emulatoren er ikke komplett. Den viser tre klasser av feil som alle ligger i emulatoren, ikke i koderen (ARM64 gir riktig svar på samme IR): sammenligninger på strenger og optionals gir feil boolske svar, flyttallsformateringen stopper etter de første linjene i `arithmetic` og `review_fixes`, og `varde_live` ser et levende objekt i tre programmer. I tillegg feller `fuzz_finds` med minnefeil og `word_count` skriver ordbokens nøkler i omvendt rekkefølge.

Neste runde tar dem én om gangen med et minimalt program, slik `tests/run`-runden gjorde.

## 2026-11-16 – x86: første feil isolert

La inn en midlertidig `VARDE_RUN_ONE`-bryter i x86-driveren (fjernet igjen) og kjørte ett program om gangen. `strings.varde` gir `true false false false` der tolken gir `true true false true`, og et minimalt program viser mønsteret: `"a" == "a"`, `"ab" == "ab"` og `"abc" == "abc"` er `false`, `"ab" < "abc"` er `false`, mens `"a" < "b"` og `"abc" < "abd"` er riktige. `rt_str_cmp` sammenligner byte for byte i en løkke og avgjør resten med lengdene til slutt; byte-løkka virker, så feilen ligger etter den. ARM64 gir riktige svar på samme IR, så det er x86-koderen eller emulatoren, ikke loweringen.

Prøvde også `Bool`-aritmetikk i et testprogram, men språket avviser det (`E1063`), så minimalprogrammet må bruke `if` i stedet for subtraksjon. Neste steg er å dumpe IR-en for `rt_str_cmp` og se hvilken blokk lengdesammenligningen havner i.

## 2026-11-16 – x86: `select` valgte feil verdi

Feilsøkingen ga til slutt en konkret feil: `Op::Select` for heltall i `crates/varde-aot/src/x86_64.rs` lastet `a` i `r11`, la `b` i `rax` og gjorde `cmovne r11, b`, altså valgte `b` når vilkåret var sant. Både ARM64 (`csel` med `a` som første operand) og IR-kommentaren (`cond != 0 ? a : b`) sier det motsatte. Følgen var at `rt_bool_to_str` alltid ga `false`, som forklarte de fleste feilene fra forrige runde: `"a" == "a"` ble `false` fordi `rt_str_eq` er riktig, men teksten ble bygget fra en bool som ble snudd.

Rettelsen er å laste `b` først og `cmovne r11, a`, med en ny test `select_picks_an_int_by_condition` som krever 7 for `select(7, 9, 1)` og 9 for `select(7, 9, 0)`. Etter den ble `strings.varde` grønn, og flere av de andre programmene med.

Det som fortsatt feiler på x86-64 er en egen klasse: programmer som itererer over `[String]` henger i emulatoren. `for x in ["a", "b"] { }` bruker opp de to millionene stegene, mens ett element og `[Int]` går bra. Tracing av `rip` hvert hundretusende steg viser at samme funksjonsprolog («er argumentet 0?») kjøres igjen og igjen, så det er rekursjon i referansetellingen som ikke terminerer. Det er neste steg.

Midlertidige hjelpere for feilsøking (`VARDE_RUN_ONE`, dumping av IR og `rip`) er tatt ut igjen; bare miljøvariabelen for å kjøre ett program blir stående, og den slår ikke av kravet om minst 40 programmer når den ikke er satt.

## 2026-11-16 – emulatoren leste flyttallsflagg i hopp etter heltallssammenligning

Etter `select`-fiksen var det tolv programmer igjen, og felles for de fleste var at loggen var tom eller avkortet nettopp der et flyttall skulle skrives. Sporing av `rip` viste at `main` forlot funksjonen via fellepilogen med fellekode 0: hoppet `cmp dword [r15+0x18], 0; je` ble ikke tatt selv om feltet var null.

Årsaken lå i emulatoren, ikke i koderen: `83 /7` (sammenligning med en liten konstant) skrev rett til `self.flags` og ryddet ikke `fcmp`, som holder CF/ZF/PF fra forrige `ucomisd`. `condition()` foretrekker `fcmp` når den er satt, så alle hopp etter en flyttallssammenligning ble avgjort av gamle flyttallsflagg. Rettingen er å gå via `set_flags`, som nuller `fcmp`, og en ny test (`an_integer_branch_ignores_earlier_float_flags`) som feiler uten rettingen.

Samtidig ble stegbudsjettet i emulatoren hevet fra to til førti millioner: `recursion.varde` regner `fib(20)` og `ack(2, 3)` i uoptimalisert kode, og brukte opp de to millionene uten at noe var galt.

Etter dette gir 35 av 40 `tests/run`-programmer samme logg som tolken. Igjen er `cow_nested`, `shared_capture` og `while_let_queue` (lekkasje på 1–2 objekter etter `rt_arr_reserve`), `throw_midway` (logger bare første linje) og `fuzz_finds` (felle 1, minne).

### Lekkasjen etter `leggTil`

`var a = [1]; a.leggTil(2)` gir «objects still alive: 1» på x86, og tallet er det samme om en legger til to, fire eller seks elementer. Da er det ikke den gamle bufferen som blir liggende for hver vekst; enten bommer `live`-globalen med én på den første veksten, eller så frigis ikke arrayen ved slutten av `main`. `let a = [1, 2]` uten vekst er ren, så det er `rt_arr_reserve`-veien som skiller. Videre: instrumenter `freelists` og `live` i emulatoren og se hvilken av de to det er.

### Over-frigjøring av en tom Optional

Den minste saken så langt: `let o: String? = nil` og deretter `print("x")` gir «objects still alive after main: -1» på x86, mens `let o: Int? = 5` med samme `print` er ren, og `let o: Int? = nil` med to `print` også er ren. At det avhenger av hvor mange uttrykk som er i `main`, betyr at det er registerbruken som avgjør om feilen slår til, ikke selve typen. Feilen må ligge i `rt_release`: den skal returnere uten å gjøre noe når pekeren er 0, og ellers se på referansetallet, men på x86 kalles `free` én gang for mye. Neste steg er å dumpe IR-en til `rt_release` for dette programmet og sammenligne hoppene med det ARM64-koderen lager.

### Roten til lekkasjene: vertskallet ødela kallør-ødelagte registre

Den minste saken var `let o: String? = nil` + `print("x")`, som ga `objects still alive after main: -1`. IR-en til `main` slutter med `Call(0)` (vertskallet `log_write`) og deretter to `Call(2)` (`rt_release`). Vertskallet fikk argumentene sine i `rsi`, `rdi`, `r8` og `r9` (`HOST_ARGS`), men disse er kallør-ødelagte under plattformens ABI, mens `INT_MAP` bruker dem som allokerbare registre. Etter `log_write` kunne derfor en levende verdi ha forsvunnet, og `rt_release` fikk feil peker – noen ganger en peker som allerede var frigitt, derav `live` lik -1, og i andre programmer en peker som aldri ble frigitt, derav lekkasjene.

Egenfunksjonene redder seg fordi hver funksjon lagrer de allokerbare registrene den bruker i prologen; verten er Rust-kode og følger bare ABI-en. Rettingen er at `encode_host_call` lagrer `rsi`, `rdi`, `r8`, `r9` og `r10` på stakken før argumentene settes og henter dem tilbake etter kallet. Etter det går alle 40 kjøreprogrammene gjennom x86-64-driveren, og testen er ikke lenger `#[ignore]`-merket.

### Spec-korpuset på AOT: driveren fant to feil med én gang

Oppgave 8 trengte en driver som kjører korpuset gjennom AOT i stedet for tolken. Emulatoren flyttet først til `tests/support/emu.rs`, slik at både `emu.rs` og `spec.rs` kan bruke den, og den fikk `run_sized` fordi driveren trenger å si hvor stor den lineære hukommelsen er (bufferen er større: den rommer tabellsiden og plassen `memory.grow` kan gi ut).

Første kjøring krasjet i `address.wast`: emulatoren leste utenfor minnet. Årsaken var ekte kodefeil, ikke driverfeil. `address()` la til minneoffsetten med `alu_imm32`, som fortegnsutvider, så `offset = 0xffffffff` ble til `-1`; deretter kunne `offset + bredde` vikle rundt til 3 og passere grensesjekken. En lesing med stor offset slapp altså gjennom på ekte maskinvare også. Offsetten lastes nå i et 32-bits register, som zero-utvider, og `a_huge_memory_offset_traps_instead_of_wrapping` feiler uten rettingen.

Andre feil var i driveren: den sendte inn modulens opprinnelige minnestørrelse ved hvert kall, så `memory.size` så bort fra `memory.grow`. Nå leses instansens egen størrelse. Etter det er det 7 feil igjen i 5 615 saker, alle i `switch.wast`, der `br_table` med flere armer hopper til feil blokk. Driveren er `#[ignore]`-merket til den er rettet.

### `br_table`-feilen er i senkingen, ikke i kodingen

For å finne de sju gjenstående sakene dumpet jeg IR-en til `switch.wast`. `arg` senkes til fem blokker. `B2` (innkomsten for indeks 1) regner `Num(106) [Reg(16), Reg(3)]`, men `Reg(16)` blir aldri definert noe sted i funksjonen, og konstanten 1000 ligger i `Reg(6)` som ingen bruker; `B4` bruker på sin side `100` der den skulle hatt 1000. Udefinerte virtuelle registre leses som 0, så `arg(0)` gir `10 + 0 = 10` i stedet for `10 + 100 + 0 = 110`, som er nøyaktig det korpuset melder.

To IR-tester med henholdsvis én og tre armer går grønt, så `br_table`-kodingen og `pass_args` er riktige. Feilen må ligge i hvordan senkingen holder verdistakken når en blokk med resultat står inne i et foldet uttrykk: en verdi som skulle vært konstanten 1000 forsvinner og erstattes av et register som aldri blir skrevet. Neste steg er å lese blokk-/`End`-håndteringen i `crates/varde-aot/src/lib.rs` med dette som spor.

### Rettingen: hver blokk husker hvor høy verdistaken var

`br_table`-sakene skyldtes at `Instr::End` popet blokkens resultater fra verdistaken selv når kroppen endte i `br_table`. `terminate()` lager en ny, tom blokk uten å røre staken, så etter `br_table` lå de omsluttende uttrykkets verdier (10, 100, 1000) fortsatt der. `End` poppet da 1000 som om den var blokkens resultat og sendte den til sammenslåingsblokken, mens `1000 + …` etter blokken leste 100 i stedet — eller et register som aldri ble skrevet.

`Frame` har nå `height`, stakkhøyden ved blokkstart, og `block_args()` popper bare når `stack.len() >= height + results.len()`. Ellers settes staken tilbake til `height` og resultatene blir ferske registre, som er riktig for en kropp som ikke faller gjennom. Etter det går hele korpuset grønt: 5 538 `assert_return` og 70 `assert_trap`, ingen feil.

Det som gjenstår på oppgave 8 er moduler med importer: 4 545 saker ligger i moduler som låner minne, globale eller funksjoner fra en modul tidligere i samme fil, og driveren instansierer én om gangen. Tolkens tall er 6 870 og 157.

### ARM64-driveren: ABI-en har bare åtte argumentregistre

Den native driveren krasjet med stakkoversvømmelse allerede i `address.wast`. Trampolinen hentet måladressen fra `x8` og instansen fra `x9`, men AAPCS64 gir bare `x0`–`x7`: det åttende og niende argumentet havnet i `x7` og på stakken, så `blr` hoppet til søppel. Trampolinen tar nå en kontekstpeker i `x0` (ut-buffer, mål, instans), sju argumenter i `x1`–`x7`, og laster mål og instans fra konteksten.

To småting til kom fram: en modul uten funksjoner gir tom kode, og `mmap` av null byte feiler (én `ret` løser det), og `(memory 0 0)` gir null sider å mappe. Etter det gir ARM64 og x86-64 nøyaktig samme tall: 5 538 returer, 70 feller, null feil.

### clz, ctz og popcnt, og to eldre feil de avdekket

`i32`/`i64`-korpuset ble avvist fordi `clz`, `ctz` og `popcnt` manglet i begge koderne. På x86-64 bruker de `bsr`/`bsf` (med egen håndtering av null, der målet er udefinert) og `popcnt`; emulatoren fikk `0F BC`, `0F BD` og `F3 0F B8`. På ARM64 bruker de `clz` og `rbit`+`clz`, mens `popcnt` er SWAR-sekvensen med masker, siden den ikke krever valgfrie vektorinstruksjoner.

Med opkodene på plass kjører korpuset 6 276 `assert_return` og 90 `assert_trap` mot 5 538 og 70 før. Da dukket to eldre feil opp: variable skift og rotasjoner gir 0 på x86-64 når telleren kommer fra en parameter, og `rem_s(MIN, -1)` feller med kode 4 der svaret skal være 0 på begge arkitekturer. Begge står i `docs/STUBS.md`, og driveren er `#[ignore]`-merket til de er rettet.

### rem_s rettet, skiftene gjenstår

`rem_s(MIN, -1)` skal gi 0, ikke felle. I stedet for å hoppe over divisjonen bytter koden divisor til 1 når tilfellet oppdages, som gir samme svar uten at maskinvaren feiler; det virker på begge arkitekturer og `the_signed_remainder_of_the_smallest_value_is_zero` dekker det.

Skiftene er derimot ikke løst. `shift()` leste verdien inn i `rax` etter at telleren var hentet, og en teller som bodde i `rax` ble dermed overskrevet; den leses nå først, og `a_variable_shift_reads_its_count_first` går grønt med samme form som korpuset. Korpuset feiler likevel på alle skift med en teller fra en parameter, så feilen ligger et annet sted i samme vei — trolig i samspillet med registerfordelingen i den senkede funksjonen. Driveren er `#[ignore]`-merket til den er funnet, og `docs/STUBS.md` har detaljene.

### Skiftfeilene satt i emulatoren

Jakten på skiftene endte et annet sted enn antatt. IR-en til korpusets `shl` er identisk med den isolerte testen som gikk grønt, og den genererte koden var riktig (`mov ecx, count` før `shl eax, cl`). Feilen var i emulatoren: `shift()` masket telleren med `0x3F` også når operanden var 32 bit, mens maskinvaren bare ser fem bit; da ble et skift på 1 behandlet som et skift på 33 og ga 0. Samme sted roterte `rol`/`ror` i 64 bit, så `rotl(-1, 1)` ble `0xFFFF_FFFE` i stedet for `-1`. Begge er rettet ved å maskere telleren etter operandbredden og rotere innenfor `u32` når `rex.w` er av.

`rem_s(MIN, -1)` er også rettet: i stedet for å felle bytter koden divisor til 1 når overløpstilfellet oppdages, som gir 0 uten at maskinvaren feiler.

`spec_corpus_on_x86` og `spec_corpus_on_arm` er tilbake uten `#[ignore]`, og begge gir 6 276 `assert_return`, 90 `assert_trap`, 3 785 hoppet over og 0 feil. Det som hoppes over er moduler med importer, `get`-aksjoner og post-MVP-instruksjoner, som tolken også hopper over i dag.

### f32-konverteringene

`i32.trunc_f32_s/u`, `i64.trunc_f32_s/u`, `i32.reinterpret_f32` og `f32.reinterpret_i32` manglet i begge koderne. Fordi en f32 utvides eksakt til en f64, leses enkeltpresisjonen inn og utvides (`cvtss2sd` på x86-64, `fcvt` til dobbel på ARM64) før den går gjennom de samme grensesjekkene og den samme konverteringen som f64-variantene; bare opkoden normaliseres først. Reinterpret er bitflytting i den lave halvdelen (`movd` på x86-64, `fmov Wd, Sn` / `fmov Sd, Wn` på ARM64).

`f32.wast` gir nå 2 500 `assert_return` og 0 feil på begge arkitekturer. Hele korpuset er 6 344 `assert_return`, 90 `assert_trap`, 3 716 hoppet over og 0 feil, mot 6 276/90/3 785 før.

### Mettende trunkering, og hva som egentlig holder `conversions.wast` tilbake

`Op::TruncSat` fantes i IR-en, men begge koderne avviste den. ARM64 gjør hele jobben nativt: `fcvtzs`/`fcvtzu` svarer 0 for NaN og klemmer ved endene av målbredden, akkurat som spesifikasjonen. x86-64 har ingen slik instruksjon, så `trunc_sat` sjekker NaN med en uordnet `ucomisd` (gir 0), sammenligner mot grensene i dobbel presisjon og klemmer til `INT_MAX`/`INT_MIN`/`UINT_MAX`/0 før den konverterer; den øvre halvdelen av `u64` går via fratrekk av 2^63 og xor av fortegnsbiten, slik f64-varianten allerede gjorde. `saturating_truncation_clamps_instead_of_trapping` prøver alle åtte opkodene med 2,5, NaN, +uendelig og -uendelig.

Opkodefordelingen kostet to forsøk: `single` er `n % 4 < 2` og typen er `(n / 4) * 2 + n % 2`, ikke `n % 2` og `n / 2`. Testen fanget begge.

`conversions.wast` er likevel fortsatt overhoppet, og grunnen er en annen enn antatt: modulen bruker også `i32.wrap_i64` (0xAC), `i64.extend_i32_s/u` (0xAD/0xAE), `f32.convert_i32_s/u` og `f32.convert_i64_s/u` (0xB2–0xB5) og fortegnsutvidelsene (0xC0–0xC3), som ingen av koderne har. Det står i `docs/STUBS.md` og er neste steg.

### Resten av konverteringene, og `conversions.wast` kommer med

`i32.wrap_i64` (0xA7), `i64.extend_i32_s/u` (0xAC/0xAD), `f32.convert_i32_s/u` og `f32.convert_i64_s/u` (0xB2–0xB5) og fortegnsutvidelsene (0xC0–0xC3) er kodet i begge backends. Enkeltpresisjonskonverteringene går via dobbel og smalnes til slutt, som runder nøyaktig én gang. x86-64 bruker `movsx`/`movsxd` og skift for `extend_i32_s`; ARM64 bruker `sxtb`, `sxth` og `sxtw`.

Opkodetabellen min var feil to ganger underveis: `i32.wrap_i64` er 0xA7, ikke 0xAC, og `0xAC/0xAD` er `extend_i32_s/u` — `0xAE/0xAF` er `trunc_f32`. Clippy fanget overlappet i match-armene, som er grunnen til at det ble synlig.

Fila gir nå 526 `assert_return` og 67 `assert_trap`, som er nøyaktig tolketallene. De 41 feilene som gjenstod, var driverens trap-tekstmatching: kode 4 dekker både «integer overflow» og «invalid conversion to integer», og bare den første var godtatt.

### Konverteringene er komplette, men ni asserts avviker

Etter at `wrap_i64`, `extend_i32_s/u`, `f32.convert_*` og fortegnsutvidelsene kom inn, lower `conversions.wast` og gir 526 `assert_return` og 67 `assert_trap` — tolketallene. Hele korpuset er nå 6 870 `assert_return` og 157 `assert_trap`, også det identisk med tolken.

Ni asserts svarer likevel feil, og de faller i to grupper. `f32.convert_i64_s/u` går via dobbel og smalner til slutt, som avrunder to ganger og bommer med én enkeltpresisjons-ulp for store verdier; riktig løsning er `cvtsi2ss` (`F3 0F 2A`) med halveringsknepet gjort i enkel presisjon, og emulatoren må kunne instruksjonen før testen kan bevise det. `i32.trunc_f64_s` feller dessuten for verdier i det åpne intervallet mellom −2^31−1 og −2^31, der spesifikasjonen sier at trunkeringen gir −2^31; grensen skal være −2^31−1, ikke −2^31, på begge backends.

Driveren er derfor `#[ignore]`-merket igjen, med begge gruppene og de eksakte assertion-numrene i `docs/STUBS.md`.

### ARM64 er grønn på hele korpuset, x86-64 mangler fem

Grensen for `i32.trunc_f64_s` skulle være −2³¹−1 og ikke −2³¹, slik at det åpne intervallet mellom dem fortsatt trunkerer til −2³¹. Med den rettelsen og `scvtf`/`ucvtf` for i64-konverteringene er hele korpuset grønt på ARM64, som kjører nativt: 6 870 `assert_return`, 157 `assert_trap`, 0 feil.

x86-64 kjører i emulatoren og har fem avvik igjen, alle i `conversions.wast`: #85 der `i32.trunc_f64_s(-2147483649.0)` skal felle men returnerer −2³¹, og #450–453 der `f32.convert_i64_u` ligger én enkeltpresisjons-ulp for lavt. To kandidatårsaker er notert: om `ucomisd`-flaggene i emulatoren stemmer ved likhet, og om halveringsknepet (`(x>>1)|(x&1)`) faktisk bruker x' laveste bit etter at `RDX` er skrevet. ARM-testen står aktiv som bevis; x86-testen er `#[ignore]`-merket med de fem numrene.

### Fem konverteringsavvik jaget, tre forsøk, tilbake til grønt

De ni avvikene i forrige runde ble redusert til fem, men ikke til null. Grensen for `i32.trunc_f64_s` ble flyttet til −2³¹−1 (både inklusiv og eksklusiv variant prøvd, med `JGE`, `JA` og byttet `ucomisd` pluss `JB`), i64-konverteringene til enkel presisjon ble kodet både med `cvtsi2ss` pluss halveringsknep og med ARM `scvtf`/`ucvtf`, og halveringsknepet ble rettet til å bruke x' laveste bit i stedet for konstanten 1.

Resultatet var stabilt fem feil, og de samme fem dukket opp uansett hvilken av de to testene som ble kjørt alene: #85 (`i32.trunc_f64_s(-2147483649.0)` feller ikke) og #450–453 (`f32.convert_i64_u` én ulp for lavt). At begge backends svarer likt peker på noe felles — driverens forventningsverdier eller en delt forutsetning i korpuskjøringen — og ikke på kodegenereringen. En tidligere kjøring viste 0 feil for ARM64, men den lot seg ikke reprodusere, så den telles ikke som bevis.

Etter tre tilnærminger er koden derfor tilbakeført til `dfe2d51`, som er grønn, og de ni avvikene står fortsatt i `docs/STUBS.md`. Neste runde bør begynne med å skrive ut den forventede verdien slik driveren parser den, før noe mer endres i backendene.

## 2026-11-17 – V7: hele spec-korpuset grønt på begge arkitekturer

### Utskriften: driveren hadde rett, det var ni feil

En midlertidig test skrev ut hver assert slik driveren leser den. Forventningene var riktige: `#82` er `i32.trunc_f64_s(-2147483648.9)` som skal gi −2³¹, og de åtte andre er `f32.convert_i64_s/u` av verdier rundt 2⁵³. Det var altså ikke fem felles feil i korpuskjøringen, men ni ekte feil i kodegenereringen – og assertion-nummeret fra forrige runde (`#85`) var feil; det er `#82`. Lærdom: skriv ut det testen faktisk sammenligner før du mistenker testen.

### Dobbeltavrunding i `f32.convert_i64_s/u`

Verdiene ligger nøyaktig på en `f32`-midt etter at de er avrundet til `f64`. `0x8000008000000001` er 2⁶³ + 2³⁹ + 1; i `f64` blir det 2⁶³ + 2³⁹, som er halvveis mellom 2⁶³ og neste `f32`-nabo, og den andre avrundingen velger den jevne – altså 2⁶³ i stedet for 0x1.000002p+63.

Begge backends konverterer nå rett til enkel presisjon: `cvtsi2ss` på x86-64, `scvtf`/`ucvtf` med `S`-register på ARM64 (D55). På x86-64 mangler den usignerte 64-bits varianten en egen instruksjon; den halverer med `(x >> 1) | (x & 1)`, konverterer fortegnslikt og dobler med `mulss`, så den droppete biten blir en sticky-bit.

### Grensen under −2³¹

`i32.trunc_f64_s` felte for `-2147483648.9` fordi nedre grense var −2³¹. Grensen er nå −2³¹−1 og eksklusiv, siden det åpne intervallet mellom dem fortsatt trunkerer til −2³¹. Konstanten ble først skrevet `0xC1E0_0000_2000_0000`, som er −2147483904 fordi mantissen `0x20_0000` havnet på feil plass; den nye trap-testen feilet umiddelbart på nettopp det tilfellet, og riktig verdi er `0xC1E0_0000_0020_0000`.

### Bevis

- `spec_corpus_on_x86` og `spec_corpus_on_arm` er ikke lenger `#[ignore]`-merket: 99 moduler gir 6 870 `assert_return` og 157 `assert_trap` med 0 feil på begge – samme tall som tolken. 3 122 former hoppes over (se `docs/STUBS.md`).
- `emu::single_precision_converts_round_once` og `jit::single_precision_converts_round_once` prøver `f32.convert_i64_s/u` på tolv verdier rundt fortegnsgrensen og 2⁵³ mot Rust sitt eget `as f32`, pluss spesifikasjonens svar for `0x8000008000000001`.
- `trunc_i32_s_below_the_minimum` på begge arkitekturer og `(0xAA, -2147483649.0)` i trap-testen dekker begge sider av den nye grensen.
- `just check` grønn, også med korpuskjøringen aktiv (den er nå en del av `cargo test --workspace`).

## 2026-11-17 – V7: fuzz av kodegenereringen (oppgave 9)

Målet er at vilkårlige validerte moduler gir kjørbar kode og samme svar som tolken. Første forsøk muterte korpusmoduler på byte-nivå og sammenlignet. Det ga 23 kodede moduler av 612 og 28 sammenligninger: en byte-endring treffer nesten alltid en LEB-lengde eller en seksjonsramme, så nesten alt avvises før koderen ser det. Å styre mutasjonene til kodeseksjonen (id 10) hjalp lite (183 av 2 448).

Derfor to fôr i `crates/varde-aot/tests/fuzz.rs` (D56):
- En generator som bygger et veltypet program fra en stakkmodell: en konstant, så 6–23 opkoder fra en tabell med (opkode, stakkform, resultat) for alle numeriske opkoder i begge bredder, konverteringene, `reinterpret`, fortegnsutvidelsene og `select`, så `drop` ned til én verdi av resultattypen. Alle 400 programmene ble godtatt og kjørt: 301 samme verdi, 99 felle på begge sider.
- De muterte korpusmodulene beholdes fordi de treffer strukturelle feil generatoren aldri lager: 2 448 mutanter, 183 kodet, 127 samme verdi, 5 felle på begge, 0 uenigheter.

NaN sammenlignes som lik når begge er NaN, siden to motorer kan velge ulik payload uten at svaret er uenige. Mutanter med import, `start` eller `memory.grow` hoppes over: import og `start` gir ulikt utgangspunkt, og vekst gir ulik minnestørrelse når fuzz-kjøreren ikke gir rom – det dekkes av korpusdriveren. Frøet er fast, og utskriften tar med programmets bytes, så en feil kan spilles av igjen.

`x86`-kjøreren flyttet til `tests/support/aot.rs` slik at korpusdriveren og fuzz bruker samme instansoppsett, med `reserve` som parameter: korpuset gir 1 024 sider til `memory.grow`, fuzz gir null. `just check` grønn med begge fuzz-testene aktive.

## 2026-11-17 – V7: benchmark mot Rust (oppgave 10) – målet er ikke nådd

Første forsøk målte en enkel sum-, minne- og fib-kjerne og ga 0 ns, 32,96x og 4,12x. Tallene var ugyldige: LLVM bretter sum-løkka til en formel, vektoriserer fyll-og-summér-løkka og omformer `fib`, så Rust-siden ikke lenger gjorde den samme jobben. `black_box` på argumentet var ikke nok.

Kernene har derfor en seriell avhengighet (et lineært kongruenssteg per iterasjon), som ingen optimerer bort, og målingen tar én kjøring per måling, beste av 20, vekselvis AOT og Rust (D57). Da ble tallene stabile og ekte, ARM64 kjørt nativt (x86-64 kan ikke times her, D41):

| kjerne | AOT | Rust | forhold |
|---|---|---|---|
| hash | 656–850 µs | 258–319 µs | 2,54–2,66 |
| memory | 1,31–1,34 ms | 493–517 µs | 2,60–2,66 |
| recursion | 1,21–1,30 ms | 295–326 µs | 3,99–4,11 |

To kjøringer er tatt med fordi maskinen ikke er stille: AOT-tiden for `hash` svingte 30 % mellom dem, så forholdet er omtrent 2,6x og 4,0x, ikke et presist tall. Målet er innen 2x. Det er ikke nådd, og testen svekkes ikke for å komme dit: `bench::aot_against_rust` står som gate og feiler i `just bench` til koden er rask nok.

Diagnosen fra IR-en: hash-løkka er 11 IR-instruksjoner der Rust har 4. Hver lesing og skriving av en lokal går gjennom en `Copy` til en fersk virtuell register (`local.get` gir `Copy Reg(1) → Reg(5)`, `local.set` gir `Copy Reg(9) → Reg(1)`), og konstantene lastes på nytt i hver iterasjon. Rekursjonen betaler i tillegg full ramme, argumenter på stakken og en prolog som sparer alle allokerbare registre. Tiltakene står som oppgave 10b: lokalverdier i samme virtuelle register innenfor en blokk, konstanter brettet inn i operanden, og registerargumenter for kall med få argumenter.

## 2026-11-17 – V7 10b: lokalverdier uten kopi, og en ugyldig rekursjonsbaseline

Første tiltak i 10b var å slutte å kopiere hver lesing og skriving av en lokal (`local.get` ga `Copy Reg(1) → Reg(5)`, `local.set` ga `Copy Reg(9) → Reg(1)`). Senkingen holder nå en «gjeldende» register per lokal i `Build::local_cur` (D58): en lesing bruker den direkte, en skriving flytter bare hvilken register som er gjeldende, og verdiene skrives tilbake til de kanoniske lokalregistrene ved hver blokkgrense (`flush_locals`). Det fjernet tre av elleve IR-instruksjoner i hash-løkka, og `hash` gikk fra 2,66x til 2,25x mens `memory` gikk fra 2,66x til 2,35x.

Første forsøk var feil, og testene fanget det: `collections` skrev ut en tom liste. Når en lokal får verdien til en annen (`local.get 1; local.set 0`), peker to lokaler på samme kanoniske register, og tilbakeskrivingen overskrev en verdi som fortsatt var i bruk. `flush_locals` kopierer derfor slike verdier til en fersk register før noen kanonisk register skrives. En lesing som fortsatt ligger på stakken når lokalen skrives, blir på samme måte flyttet i `set_local`. Etter rettelsen er alle 98 testene grønne.

To små ting til: `Const` skrives nå rett i målregisteret i stedet for via skrapregisteret (sparer en `mov` per konstant), og trapsjekken etter et kall er `ldr` + `cbnz` i stedet for `ldr` + `cbz` + `b`. Å holde konstanter i registre over en løkke ble prøvd og forkastet: de blir levende fra inngangsblokken til slutten, og med ni allokerbare heltallsregistre spilte løkkas egne verdier seg ut i stedet – `hash` gikk fra 2,66x til 3,00x.

Så til rekursjonen, og her var den forrige rapporten for snill. `otool -tV` på testbinæret viser at LLVM har skrevet om naiv `fib` til en løkke med *ett* rekursivt kall per iterasjon, og at den gjør det samme med en sum av to deltrær. Rust-siden gjorde altså færre kall enn gjesten, og 4,13x var ikke et mål på kodegenerering. Kjernen er derfor en implicit tregang der høyre barns indeks avhenger av venstre resultat, som ingen slik omskriving kan gjøre; disassemblingen viser to `bl` per node, som i gjesten (D59). Med likt kalletre er tallet 7,80x, ikke 4,13x.

| kjerne | AOT | Rust | forhold |
|---|---|---|---|
| hash | 451 µs | 201 µs | 2,25 |
| memory | 1,25 ms | 531 µs | 2,35 |
| recursion | 223 µs | 28,5 µs | 7,80 |

Målet på 2x er ikke nådd. Rekursjonen betaler omtrent 20 instruksjoner per kall: argumenter på stakken (to per argument), `bl`, trapsjekk, opprydding av stakken, stakkgrensesjekk i prologen, innlasting av parametrene fra stakken og lagring/gjenoppretting av kaltebevarede registre. Rust betaler sju. Neste tiltak er registerargumenter (10b(c)), som fjerner dyttingen, innlastingen og oppryddingen på én gang, og deretter en slankere prolog. `bench::aot_against_rust` står som gate og feiler til det er gjort.

## 2026-11-17 – V7 10b: instruksjonsvalg og registerargumenter – målet er nådd

Etter D58 var `hash` 2,25x og `memory` 2,35x, og disassemblingen viste at løkkene brukte mesteparten av instruksjonene på å flytte verdier gjennom skrapregistre og på å materialisere hver konstant. Tre tiltak, hvert for seg målt (D60): operasjoner skriver rett i målregisteret, en konstant i andre operand blir et immediate (12-bit for `add`/`sub`/`cmp`, bitmask for de logiske, `lsl` for toerpotenser og skiftet add for 2^k+1), og en konstant hvis eneste bruk ble brettet, sendes ikke ut. Etter det: `hash` 1,25x, `memory` 1,28x, `recursion` 3,51x.

Feilen som nesten slapp gjennom, var i konstanttabellen: den var nøklet på register og ikke på antall definisjoner. En lokal starter som `i32.const 0` og skrives senere om gjennom `Copy`, så `cmp` mot lokalen sammenlignet med null. `tree.varde` rekurserte til vertsstacken tok slutt, og `run`-suiten (som kjører ARM64 nativt) fant det. Etter rettelsen er alle kjøreprogrammene grønne igjen.

Så kallkonvensjonen (D61). Argumenter går nå i `x0`–`x5` og `d0`–`d5`, den sjuende og senere av hver klasse på stakken, resultater i de samme registrene, og prologen lagrer heltallsregistrene i par med `stp`. Rekursjonen gikk fra 3,51x til 2,05x, altså rett over grensen.

To ting gjenstod, og begge ble funnet ved måling, ikke ved å lese koden:
- En multiplikasjon med 3 kostet `movz` + `mul`. `add rd, rn, rn, lsl #k` gjør 2^k+1 i én instruksjon. Rekursjonen gikk til 2,01x.
- Prøvde så `cmp sp, x12` i stakkgrensesjekken for å spare `mov x13, sp`. Det er feil: `subs` med `Rn=31` må kodes med det feltet satt, ellers sammenlignes `x0`. Alle ARM64-testene feilet, og rettelsen var å gå tilbake til `mov` + `cmp`. Mikrooptimaliseringen er ikke med videre.

En egen feil kostet en runde: testdriveren la argumentmatrisen på sin egen stack og sendte adressen som et heltall i kontekstmatrisen. I release behandlet optimaliseringen matrisen som død før den genererte koden leste den (SIGSEGV med adresse 0x68), mens debug var grønn. Driveren eier nå hele kallet – resultatpar, mål, instans og argumenter – i én `Box`, og pekeren sendes som en ekte peker.

Målt tre ganger på rad, ARM64 nativt (`just bench`, release):

| kjerne | AOT | Rust | forhold |
|---|---|---|---|
| hash | 224 µs | 179 µs | 1,25 |
| memory | 674 µs | 524 µs | 1,29 |
| recursion | 55,6 µs | 29,0 µs | 1,92 |

Alle tre kjøringene ga samme verste forhold, 1,92x. Gaten `bench::aot_against_rust` er grønn uten å være endret, og `just check` er grønn med hele spec-korpuset og fuzz aktivt.

Igjen før V7 kan tagges: x86-64-backenden bruker fortsatt stakken for egne kall (D61 gjelder bare ARM64), og `just ci` skal kjøres i sin helhet.

## 2026-11-17 – V7 lukket: `just ci` grønn, merget og tagget

Hele `just ci` er kjørt uten unntak: `fmt --check`, `clippy -D warnings`, `varde fmt --check` på alle eksemplene, alle workspace-testene, spec-korpuset på begge arkitekturer, fuzz-røyktesten, benchmarks og `nostd`-byggene for `x86_64-unknown-none` og `aarch64-unknown-none`. Alt grønt på første forsøk, og gaten målte 1,20x (`hash`), 1,28x (`memory`) og 1,94x (`recursion`) i samme kjøring som resten av suiten. Det er fjerde kjøring på rad under 2x, med 1,92x som verste tall før dette.

x86-64-backenden bruker fortsatt stakken for sine egne kall. Den ble ikke portert i denne runden, og grunnen er at den ikke kan måles her (D41, ingen `qemu-user`): en stor omskriving av ABI-en uten mulighet for verken å time den eller å se disassemblingen kjøre nativt ville vært arbeid uten bevis. Semantikken er den samme på begge arkitekturer – samme argumenter, samme resultater, samme trapsjekk og samme stakkegrense – så dette er en ytelsessak for x86-64, ikke en korrekthetssak. Den står i `docs/STUBS.md`, i rapportens svakheter og i `docs/STATE.md`, og er første kandidat når en maskin med x86-64 finnes.

V7 er merget til `main` med `--no-ff` og tagget `v7`. Rapporten i `docs/reports/v7.md` gir 4–5 på alle oppgavene; det laveste er gitt der beviset er svakest, ikke der arbeidet var minst. Neste milepæl er V8 (språkserver, `varde pkg`, hot reload og `.tindrapp`), og `docs/STATE.md` peker på den.

## 2026-11-17 – V8: språkserver, pakker og hot reload

V8 skulle gjøre Varde brukbar fra en editor og gjøre apper distribuerbare og oppdaterbare mens de kjører. Alle de tre delene er bygget, og `just ci` er grønn i sin helhet.

**Språkserveren.** `varde lsp` er JSON-RPC over stdin/stdout med `Content-Length`-rammer. Prosjektet har ingen tredjepartsavhengigheter, så JSON-leseren og -skriveren er egen kode (`crates/varde-cli/src/json.rs`) med `\uXXXX`, surrogate-par og en dybdegrense. Posisjoner regnes i UTF-16-kodeenheter fordi protokollen krever det; `æøå` er én enhet og emoji to. Serveren publiserer `publishDiagnostics` fra `varde_cli::check` ved åpning og hver endring, og svarer på fullføring og gå-til-definisjon fra syntakstreet, så det virker også mens filen har feil. Definisjonen velger den innerste synlige deklarasjonen, og blant like skop den siste før bruken, så skyggelegging virker. Fire tester starter en ekte `varde lsp`-prosess, skriver rammede meldinger og leser svarene. Den viktigste er `diagnostics_follow_the_text_and_count_utf16`: `fn main() { let x = "😀"; skriv(x) }` gir kolonne 26, `fn main() { let blåbær = 1; skriv(blåbær) }` gir kolonne 28, og en rettet fil gir tom liste.

**Pakker.** `varde pkg` bygger en `.tindrapp`: `VARDEPKG`, formatbyte 1, manifestlengde som fire byte liten-ende, manifestet som JSON, så WASM-modulen. Manifestet kommer fra `uses`-linjene i kilderekkefølge og gir håndtallene kontrakten krever (logg 1, appens vindu 2, så 3, 4, …; tjenester starter på 2). `restart` tas med som kildetekst. `varde.lock` skrives ved siden av kilden og har FNV-1a-64-fingeravtrykk av kilde, manifest og modul; to kjøringer gir samme fil, og en endret kilde gir et annet fingeravtrykk. En test leser pakken tilbake og avviser ødelagte containere, og en annen gjør det samme gjennom binæren.

**Hot reload.** Apper eksporterer nå `render` i tillegg til `start`; `render` tegner hele treet på nytt fra tilstanden uten å initialisere den. Det er en kontraktsendring, så kontrakten er 0.6, `api/*.vapi` er bumpet, `docs/tindr-api.md` har et eget avsnitt og `docs/FOR-TINDR.md` har linjen for den. `App::reload` laster den nye modulen, krever at data-segmentene slutter på samme offset, at antallet globale verdier er likt og at minnet har samme størrelse, kopierer så minnet fra data-slutten og utover og alle globale verdier fra den gamle instansen, og kaller `render`. Ventende vertsoperasjoner avviser byttet, fordi lukningene deres hører til den gamle koden.

Første forsøk kopierte hele minnet. Det ble forkastet før det ble skrevet ferdig: da ville den nye modulens data-segmenter blitt overskrevet, så nye tekststrenger aldri slått gjennom. Prisen for å kopiere bare heapen er at en endring som flytter data-segmentene (en lengre tekststreng) må starte appen på nytt. Det avvises med en feil i stedet for å gjette. Testene viser begge sider: `changed_view_keeps_the_count` trykker to ganger, bytter `Trykk: ` mot `Trykk = ` (samme lengde), får `Trykk = 2` og en ny trykk gir 3; `reload_refuses_a_module_with_another_layout` viser at en lengre tekst og en `main`-modul avvises uten å røre appen; og `reload_refuses_while_an_operation_is_pending` at en ventende klokke blokkerer byttet til den er ferdig.

**Bevis.** `just check` grønn, så hele `just ci` med `CI_EXIT=0`: fmt, clippy med `-D warnings`, `varde fmt --check`, alle workspace-tester, spec-korpuset på begge arkitekturer, fuzz-røyktesten, benchmarkene og `nostd`-byggene. De 12 nye testene er grønne (1 JSON, 4 LSP, 4 pkg, 3 hot reload). Benchmarken står på 1,25x (`hash`), 1,28x (`memory`) og 1,92x (`recursion`), så V7-gaten er fortsatt grønn. Rapporten `docs/reports/v8.md` gir 4–5 på alle oppgavene; det laveste er gitt der beviset er svakest (fullføring uten typer, definisjon uten felt oppslag, låsefil uten avhengighetsgraf, reload med layoutforutsetninger).

**Gjenstår, ærlig.** `varde pkg` pakker én fil, fordi `import` fra en annen pakke ikke er kompilert ennå; `varde.lock` har derfor ingen avhengighetsgraf. Hot reload krever lik datalayout, og gamle closure-blokker kan inneholde funksjonsindekser fra den gamle modulen. Språkserveren synkroniserer fullt og er ikke typebevisst. Alt står i `docs/STUBS.md`. x86-64-kallkonvensjonen fra V7 er fortsatt stakkbasert.

## 2026-11-17 – V8-herding: eierskap, closures og verktøy

**Modulbytes eies av instansen.** Motoren låner bytene fra dekoderen (D36), så `App::load_in` og `App::reload` gjorde `Box::leak` for å få en `'static` skive. Hver reload la igjen hele modulen. `varde_wasm::Instance::from_owned(Vec<u8>)` holder nå en `Box<[u8]>` i instansen og gir dekoderen en skive til den. Det er én `unsafe` i hele motoren, med invarianten skrevet ned: blokken flytter seg ikke når instansen flyttes, feltet er privat og kan ikke byttes, og det slippes etter at modulvisningen er borte. `load` for lånte bytes er uendret. Testene `owned::module_bytes_outlive_the_source_vector` og `ownership::repeated_reloads_do_not_grow_the_heap` beviser begge deler; den siste teller allokeringer i testprosessen og krever under 32 KiB vekst over 50 reloads, mens den gamle koden la igjen rundt en modul per reload.

**Closures ved reload.** En closure er en heap-blokk der `HEADER` er en tabellindeks (`lower.rs`, `closure`). Heapen ble kopiert, men indeksen pekte inn i den gamle modulen. `App::reload` krever nå likt antall funksjoner og lik tabellengde, i tillegg til datalayouten; ellers avvises byttet med «changes the closure table». `render` kaller `release` på callback-tabellen og lager en ny hver gang, så vertshendelser kan ikke treffe gamle behandlere. `a_closure_in_state_survives_a_view_edit` viser at en closure i `@tilstand` virker etter en visningsendring, og `reload_refuses_a_changed_closure_table` at en ny hendelses-closure avvises uten å røre appen. Resten er ærlig ført: to funksjoner med samme signatur kan bytte plass uten at antallet endres, og det kan ikke oppdages fra WASM uten en stabil closure-ID.

**Pakker.** `varde pkg --check` bygger pakken på nytt og sammenligner `varde.lock` byte for byte, så en utdatert låsefil avvises uten å skrive noe. `unpack` krever nå at containeren faktisk har en WASM-modul. Format 1 er uendret. Selve avhengighetsgrafen er utsatt til V9 med en skrevet modell (D65), fordi `import` mellom pakker ikke er kompilert ennå.

**Språkserveren.** Hover viser signaturen fra kilden (`fn hils(navn: String) -> String`) eller typen til en variabel. `prepareRename` og `rename` gir endringer for alle bruk i dokumentet, men bare når hvert treff løser til samme deklarasjon; ellers avvises omdøpingen. Fullføring etter `.` viser medlemmene til mottakerens deklarerte type når annotasjonen er et enkelt navn. Fire nye tester går gjennom en ekte `varde lsp`-prosess, med UTF-16-posisjoner som før.

**x86-64.** Ingen kodeendring. D66 skriver ned kostnaden og en måleplan; benchmarkgaten er urørt.

## 2026-11-17 – V8.2: closure-identitet

**Problemet.** En closure er en heap-blokk med tabellindeksen i `HEADER`, og tabellen er en posisjon, ikke en identitet. V8.1 krevde likt funksjonsantall og lik tabellengde, men to funksjoner med samme signatur kunne bytte plass uten at noen av delene endret seg. Da kalte en bevart closure feil funksjon, og med ulikt fangstoppsett kunne den lese feil offset. Analysen av A–D står i D67 og `docs/milestones/v8.2.md`.

**Løsningen.** Hver tabellplass får et fingeravtrykk av fangstoppsettet (`layout`) og koden (`code`), pluss `transient` for closures bygget i en `vis`-blokk. Metadata ligger i custom-seksjonen `varde.closures`, 24 byte per plass. Dekoderen tar nå vare på custom sections (spesifikasjonen tillater dem hvor som helst), og `Instance::custom_section` gir verten payloaden. `App::reload` krever lik tabellengde og likt fingeravtrykk for hver plass som var en ikke-transient closure; transiente behandlere hoppes over fordi `render` lager nye.

**Fellen på veien.** Første forsøk la tabellen i et data-segment og eksporterte adressen. Det så riktig ut, men allokatoren får heapstarten fastsatt under loweringen, før tabellen finnes. Tabellen havnet dermed inne i heapen, og første `alloc` overskrev den. Testen `changed_view_keeps_the_count` avslørte det: gammel modul leste en heap-blokk der tabellen skulle ligge. Custom section løser det uten å røre minnelayouten.

**Bevis.** Ti tester i `crates/varde-cli/tests/hot_reload.rs`: tekstendring beholder tilstand, closure i tilstand virker etter redigert visning, fem reloads på rad, endret closure-kropp avvises, byttede closures avvises, fjernet closure avvises, ny closure avvises, annet dataoppsett avvises, ventende arbeid avvises, og endret hendelsesbehandler er lov og virker. `just check` og hele `just ci` kjøres etter dokumentasjonen; resultatet står i rapporten.

## 2026-11-17 – V8.3: audit av closure-identitet

**Metoden.** Jeg leste V8.2-koden på nytt med spørsmålet «hvilken verdi kan overleve reload, og hvilken tabellindeks holder den?». Deretter skrev jeg prøver mot taggen `v8.2` i et eget worktree, slik at funnene er målt og ikke bare resonnert.

**Funn 1: funksjonsverdier og drop-funksjoner.** Bare closure-literaler ble merket. En funksjonsverdi er en thunk i tabellen, og alle heap-blokker lagrer en drop-indeks i `DROP`. En bevart `DROP` kunne dermed peke på en annen drop-funksjon etter en omrokkering med samme tabellengde — feil frigjøring, ikke bare feil tall. `seal_table` gir nå hver plass et fingeravtrykk etter optimaliseringen, og følger direkte kall, så en thunk som kaller en endret funksjon også endres.

**Funn 2: transient var for bredt.** `transient = f.view.is_some()` gjaldt enhver closure i en `vis`-blokk. Typesjekken forbyr tilordning i `vis`, men ikke kall: `Tekst(lagre({ ... }))` kompilerer, og `lagre` kan lagre closuren i `@tilstand`. Da overlevde den reloaden uten kontroll. Nå er det `event_closure` som markerer, og kroppen til en handler nuller telleren, så en closure laget inne i handleren og lagret i tilstand er kontrollert.

**Funn 3: `Debug` som serialisering.** `format!("{:?}", body)` er ikke stabilt på tvers av kompilatorversjoner, tar ikke med locals eller signatur, og allokerer. En kanonisk koder skriver nå signatur, resultater, locals og hver instruksjon med tag og lengder; `f64` hashes som bits. Første ordinære kjøring av den nye kontrollen avviste en endret hendelsesbehandler, fordi async-closurerens step-funksjon også ligger i tabellen og ble sealtet som ikke-transient. Den får nå samme flagg som closuren, siden den bare nås fra oppgaver laget av den plassen.

**Funn 4: metadata uten versjon.** `zip` lot en avkuttet tabell stå ukontrollert. Payloaden har nå versjon 1, og verten krever nøyaktig én oppføring per tabellplass og transient 0/1.

**FNV-1a.** Beholdt. Risikoen er omtrent 2⁻⁶⁴ for en tilfeldig kollisjon i begge felt, og en målrettet kollisjon krever stor regnekraft uten å krysse noen sikkerhetsgrense. Det er dokumentert som en endringsdetektor, ikke en identitet.

**Bevis.** Fem nye tester i `hot_reload.rs` og seks parserprøver. To av dem feiler på taggen `v8.2` (funksjonsverdi godtas, `vis`-closure merkes transient), som er ført i `docs/reports/v8.2-audit.md` sammen med CI-tallene.

## 2026-11-17 – V8.4: hot reload-escape og runtime-integritet

**Render.** `render` frigjør callback-arrayen, allokerer en ny, fyller den og kaller `ui_commit`; `start` kaller `render`, `resume` og `ui_event` bare når `dirty` er satt. Verten lagrer callback-nummeret i treet, ikke closuren. Det var altså ingen gammel funksjon som kunne kalles etter reload — men et gammelt nummer kunne treffe en **annen** handler som hadde fått samme indeks. `a_stale_callback_does_not_run_after_a_reload` ville økt telleren uten rettelsen.

**Løsningen.** En `generation`-global økes i hver `render`, og nummeret er `generation << 18 | indeks << 2 | hendelse`; `ui_event` krever gjeldende generasjon. Bilde-nummeret er en kontraktsendring, så kontrakten er 0.7 og `docs/FOR-TINDR.md` har linjen. En test for vanlig omtegning viser at også hendelser fra forrige bilde ignoreres, ikke bare etter reload.

**Globale typer og importer.** `reload` sammenlignet bare antallet globale verdier, mens `set_globals` kopierer `Value` etter posisjon. En modul med samme antall og andre typer ville fått feil tolkning. Nå sammenlignes typene, og importsignaturene, før heapen kopieres. Dette er ikke testet ende-til-ende, fordi Varde-kilden ikke kan produsere tilfellet; det står i rapporten.

**Indirekte kall.** En closure som kaller en funksjonsverdi, bruker `call_indirect`, og målet er en egen tabellplass med eget fingeravtrykk. Testen `reload_refuses_a_function_reached_through_an_indirect_call` endrer funksjonen bak funksjonsverdien uten å endre closuren, og reload avvises. `reload_refuses_swapped_function_values` dekker byttet av to mål.

**Ventende operasjoner.** `reload_after_a_pending_operation_finishes` viser avslag mens klokken sover og godtakelse etter at svaret er levert. Meldinger kan ikke bære closures (E1020, allerede dekket i `tests/check/err/message_sends_closure.varde`), og ingen vertsimporter tar eller returnerer funksjonsverdier.

**Bevis.** 20 hot reload-tester, alle grønne. Full `just ci` og benchmark står i `docs/reports/v8.4-audit.md`.

## 2026-11-17 – V8.5: siste hot reload-herding

**8-bits telleren.** V8.4 la bildenummeret i callback-tallet med 8 bits. Etter 256 render var bildet likt igjen, og et gammelt nummer kunne treffe den handleren som nå hadde indeksen. Det er ikke en teoretisk risiko: testen `an_old_callback_does_not_come_back_after_256_renders` ville feilet med den kodingen. Bildet er nå en egen i32-parameter: `ui_begin(ui, generation)` og `ui_event(callback, generation, ptr, len)`. Callback-tallet er tilbake til `indeks * 4 + hendelse`, så indeksen ikke deler biter med bildet. Kontrakten er 0.8, og Tindr må lagre bildenummeret sammen med callback-nummeret.

**Globale typer og importer.** V8.4 la inn sammenligningen, men testet den ikke. Nå bygger `reload_shape.rs` moduler med `varde_ir::Module` og `varde_wasmgen::emit` og kjører den ekte `App::reload`. Ti saker: identiske former lykkes; endret global type, rekkefølge og mutabilitet avvises; endret importnavn, importmodul, parametre, resultater og rekkefølge avvises. Etter et avslag kan den gamle formen fortsatt reloades, så den gamle instansen er intakt. Fixturveien er nødvendig fordi Varde-kilden ikke kan gi to apper med samme globalantall og ulike typer.

**Trap i render.** To varianter av samme app; den ene deler på null i `f(0)` i `render`. Reload av den andre trapper. `reload` returnerer feil, den gamle appens tre står på 0, `live()` er uendret, og `press("Øk")` virker og gir 1. Heap og globaler ble kopiert til den nye instansen, ikke tilbake, og `self.instance` byttes først etter at `render` har returnert.

**Bevis.** 22 hot reload-tester og 10 fixturtester. Full `just ci` og benchmark står i `docs/reports/v8.5-audit.md`.

## 2026-11-17 – V9 Varde 1.0

**Kompilatoren som WASM.** `crates/varde-selfhost` er en `cdylib` for `wasm32-wasip1` med et minne-ABI: verten skriver kilde i `varde_input_ptr`, kaller `varde_compile(len)` og leser modul eller diagnostikk. Ingen filsystemtilgang, 4 MiB grense, status 0/1/2. Målet er låst i `rust-toolchain.toml`.

**På egen motor.** `crates/varde-cli/tests/selfhost.rs` laster modulen med `Instance::from_owned` og kaller eksportene gjennom `varde-wasm`. Den eneste WASI-importen som kalles, er `random_get` (Rusts `HashMap`-frø), og testverten gir deterministiske bytes. Alle 15 hovedeksempler gir byte-identisk modul med den native kompilatoren og kjører med riktig `.expected` og 0 levende objekter. Tre tester grønne på 1,73 s.

**Dokumentasjon og mal.** `docs/developing-no.md`/`-en.md`, `docs/guide-no.md`/`-en.md`, `templates/app/` med Teller-appen. Malen bygges og pakkes. `just selfhost` er inn i `just ci`.

**Selvhosting – presisering.** Kompilatoren er Rust, så V9 er ikke en bootstrap av en Varde-skrevet kompilator. D72 sier at V9 mener kompilatoren på egen motor, og rapporten og STUBS fører den gjenstående muligheten. Full `just ci` grønn; se `docs/reports/v9.md`.

## 2026-11-17 – V10.0 analyse: full selvhosting

**Funn.** All kompilatorlogikk er Rust: syntax 5 355, types 5 582, ir 14 699, wasmgen 429 og driver 2 137 linjer – til sammen 28 202. Varde-koden er standardbiblioteket (316 linjer) og eksemplene; ingen kompilatorlogikk. V9-ABI-en er en Rust-`cdylib`; Varde kan ikke eksportere en tilsvarende funksjon. `File.skriv` tar tekst, men en WASM-modul er vilkårlige bytes. Flerfilspakker og pakkegrafen mangler, og ordbøker er lineære.

**Plan.** V10 er delt i V10.1–V10.8: byte-I/O og `kompilator`-ABI, lexer, parser, typesjekk, kjerne-backend, fullt språk, selvkompilering og herding. Bootstrap er stage0 (Rust) → stage1 → stage2 → stage3, med `stage2 == stage3` som bevis. Rust beholdes for motor, AOT, mock-vert, CLI og harness; kompilatorlogikken skal være Varde.

**Status.** Bare analysen er levert. Ingen kompilatorlogikk er flyttet, V9-taggen er urørt, og V10 er ikke i nærheten av å bli erklært ferdig. Se `docs/analysis/v10-selfhost.md`, `docs/milestones/v10.md` og `docs/reports/v10-analysis.md`.

## 2026-11-17 – V10.1 påbegynt: byte-utskrift fra Varde

`File.skrivBytes([UInt8])` er lagt til i `std/tindr.varde`, med en `host_builtin`-gren i `lower_ui.rs` og runtime-hjelperen `rt_bytes_pack` i `rt.rs`. Hjelperen pakker 8-byte-listeelementene til en sammenhengende buffer som `file_write` kan skrive, og oppgaven eier bufferen til verten svarer. To tester i `crates/varde-cli/tests/byte_files.rs` skriver `0, 255, 1, 128, 65` og en tom liste og leser filen tilbake byte for byte.

Dette er første byggestein i V10.1, ikke full V10.1: `File.lesBytes`, `String.fraBytes`, `kompilator`-enheten, flerfilspakker, symboltabellen og bootstrap-harnesset gjenstår. Ingen self-hosting er erklært.

## 2026-11-17 – V10.1: binær I/O komplett

`File.lesBytes(forskyvning:antall:)` leser rå bytes via `file_read` inn i en midlertidig strengblokk. Når `await` fullfører, kopierer `rt_bytes_unpack` de faktisk leste bytene til en `[UInt8]`, slik at arrayet ikke deler buffer med oppgaven. `String.fraBytes` pakker arrayet med `rt_bytes_pack` og validerer UTF-8 med `rt_utf8_valid`, som avviser overlong former, surrogater og verdier over U+10FFFF; ugyldige bytes gir nil.

Fire tester i `crates/varde-cli/tests/byte_io.rs` dekker NUL/ugyldig UTF-8, gyldig `æ`, avvist `C3 28` og tom fil. Sammen med de to `skrivBytes`-testene er byte-rundturen ende-til-ende bevist gjennom kompilering, `App::load`, UI-trykk, `settle()` og mock-vertens filsystem. Resten av V10.1 gjenstår; dette er ikke selvhosting.

## 2026-11-17 – V10.1: kompilator-enhet og V9-ABI

`kompilator` er en ny additiv enhet. Funksjonene er stateless; `fn kompilere(kilde: String) -> [UInt8]` blir til V9-eksportene `varde_input_ptr`, `varde_input_capacity`, `varde_compile`, `varde_result_ptr/len` og `varde_error_ptr/len`. Kilden kopieres til en String, valideres som UTF-8, sendes til den Varde-skrevne funksjonen, og resultatet pakkes til en rå byteblokk. For stor eller ikke-UTF-8 kilde gir status 2 og en diagnostikk i feilbufferen.

Testene i `compiler_unit.rs` bruker en identitetsfunksjon som ABI-fixture. De beviser eierskap, bufferpekere, lengder, UTF-8-avvisning og manglende `kompilere`-funksjon, men de er ikke en kompilator og oppfyller ikke «hello»-kriteriet. Symboltabellen gikk fra HashMap til BTreeMap for deterministisk iterasjon, med test for 2 000 symboler, skyggelegging og duplikater.

## 2026-11-17 – V10.1: flerfilspakker

`varde_cli::package` oppdager `.varde`-filer rekursivt, sorterer dem og leser dem som UTF-8. Hver fil parses for importer; samme-pakke-importer må peke på en eksisterende modul, og grafen sjekkes for sykler før kompilering. Filene slås sammen i modulnavn-rekkefølge, så resultatet er uavhengig av filsystemets enumerasjonsrekkefølge. Importlinjer fjernes linjevis for å bevare linjenumre.

Første versjon er bevisst enkel: samme-pakke-moduler deler navnerom, aliaser brukes ikke, og importer fra andre pakker avvises med en tydelig feil. Seks tester dekker tverrfil-bruk, determinisme, manglende import, syklus, duplikat og ekstern import. `varde build <mappe>` bruker den nye stien.

## 2026-11-17 – V10.1: bootstrap-skjelett og status

`varde_cli::bootstrap` har Stage0–Stage3, deterministiske artefaktnavn og et harness som bruker den eksisterende Rust-kompilatoren (stage0) til å bygge `stage1.wasm` fra en `kompilator`-enhet. `run` avviser stage1–stage3 eksplisitt fordi kompilatorlogikken ikke finnes. `verify_identical` sammenligner to filer, men påstår ikke at kjeden er kjørt. Fire tester dekker stage0-bygg, avvisning, manglende kilde og byte-sammenligning.

V10.1-infrastrukturen er dermed levert, men V10.1 er ikke formelt ferdig: analysens akseptanse krever at en Varde-kompilator bygger «hello», og det krever lexer/parser/backend (V10.2–V10.6). Ingen slik logikk er skrevet, og V10.2 er ikke startet.

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` og `just check` er alle grønne etter oppryddingen. `just ci` er ikke kjørt fordi milepælen ikke er ferdig.

## 2026-11-18 – V10.1-akseptansen: avhengighetsanalyse

Analyserte `compiler_entry`, V9-ABI-en, bootstrap-harnesset og V10.1-kriteriet. Konklusjonen er at V10.1-akseptansen ikke kan lukkes med dagens arkitektur uten å gjøre en av to forbudte ting: la Rust kompilere på vegne av `kompilator`-enheten, eller returnere en hardkodet hello-modul. Det finnes ingen Varde-lexer, parser, typesjekk eller WASM-backend å kjøre i enheten.

Fant også en konkret ABI-mangel: `compiler_entry` godtar bare `fn kompilere(String) -> [UInt8]`, avviser `throws`/`Result`, og `varde_compile` returnerer 0 for enhver returverdi. En ekte kompileringsfeil kan derfor ikke rapporteres, så negativtesten for kompilatorfeil kan ikke skrives meningsfullt før ABI-en utvides.

Ingen kode er endret og V10.2 er ikke startet. D76 og milepælsfilen fører den reviderte planen: V10.1a er fundamentet, V10.1b er en egen hello-gate etter V10.2–V10.5, og V10.1-merket settes ikke før gaten er grønn.

## 2026-11-18 – V10.2: første Varde-lexer

`compiler/lexer.varde` er skrevet som et Varde-bibliotek uten `fn main` eller egen ABI. Det leser UTF-8 med BOM, mellomrom, identifikatorer (inkludert æøå og andre Unicode-bokstaver), engelske nøkkelord og norske aliaser, `#språk norsk`/`#lang en` med etterfølgende `//`-kommentar, linje- og blokkommentarer som kan nøstes, tall med `0x`/`0b`/`0o`, `_`, desimalpunkt, eksponent og 64-bits overflyt, og strenger med `\n`, `\t`, `\r`, `\0`, `\\`, `\"`, `\u{...}` og `\(...)`-interpolasjon. Feilene har kode og byte-spenn; tall som følges av bokstaver får samme token- og feilspenn som Rust-lexeren.

Testen `crates/varde-cli/tests/lexer_varde.rs` genererer en Varde-`main` med korpuset som strengliteraler. Stage0 kompilerer driveren, `varde-host-mock` kjører den på `varde-wasm`, og Rust sammenligner en kanonisk dump med `varde_syntax::lex_all`. Korpuset er alle 22 eksempler, 182 parse-caser og 49 kjøreprogrammer, altså 253 filer. Første grønne kjøring:

```text
running 1 test
test varde_lexer_matches_rust_on_corpus ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 105.32s
```

Funnene underveis var reelle avvik, ikke bare testtilpasning: Varde lexet `>>` som ett symbol mens Rust gir to `>`; en uavsluttet blokkkommentar havnet i kommentarlisten; et ukjent direktiv la igjen et kommentarspenn; et ukjent escape-spenn var to byte i stedet for én; et tall som fulgte en bokstav, fikk for kort feiltoken; og 64-bits overflyt ble ikke oppdaget. Alle er rettet i lexeren, ikke i forventet utdata.

Dette er ikke full V10.2. SourceMap/`VARDESRC/1`, en tospråklig feilkatalog og deterministisk fuzz gjenstår, og tall lagres som normalisert literalskrivemåte i stedet for `u64`/`f64` (D77). Testen tar rundt 105 s fordi hele korpuset kjøres i én Varde-`main`; den er ikke kjørt i `just ci` ennå. `cargo fmt --all --check` og clippy for testen er grønne.

## 2026-11-18 – V10.2 ferdig: SourceMap, katalog, fuzz og hele gaten

**SourceMap og konvolutt.** `compiler/source_map.varde` eier filene, linjestartene og `VARDESRC/1`-konvolutten. Rå tekst blir én fil med stien `<input>`. Konvoluttfeilene E0020–E0026 dekker header, lengder, avkutting, ugyldig UTF-8, tomme felt, duplikate stier og for mange filer. `line_col` teller kode punkter, og `render_error` gir fil, linje, kolonne, kildeutdrag og markør. Testene inkluderer flerfilskonvolutt, alle feilklassene og ugyldig UTF-8 uten krasj.

**Tospråklig katalog.** `compiler/diagnostics.varde` har E0001–E0014, E0126 og E0020–E0026 på engelsk og norsk. `LexError` og `SourceMapError` bærer bare kode, spenn og en liten `detail`. Testen krever at hver kode finnes på begge språk, at tekstene er forskjellige, og at detaljene for E0001/E0012/E0025 er riktige.

**Fuzz og tall.** `compiler/fuzz.varde` bruker en fast LCG, 56 biter og 1 000 frø; frøet skrives før hver kjøring, og hele kjøringen gjentas med byte-identisk utdata. Talltesten dekker alle prefikser, `_` i heltall/brøk/eksponent, fortegn i eksponent, `u64::MAX`, overflyt, hex-grensen og `0x` uten sifre. Heltallsoverflyt gir E0008; skrivemåten bevares (D77).

**To feil funnet av testene.** Et ukjent escape foran et flerbyte-tegn hoppet to byte i stedet for `1 + tegnets_bytelengde`, slik at en enslig fortsettelsesbyte felte `String.fraBytes(...)!`. Fuzz-frø 99 er regresjonen. Samme sted markerte Varde hele det escapede tegnet, mens Rust markerer bare backslash; spennet er rettet til `start..start+1`.

**Utvidet korpus.** Fire syntetiske saker er lagt til differensialkorpusen: tallgrenser, flerbyte-escape, en konvolutt lest som kilde, og nøstede kommentarer med direktiv. Korpusen er dermed 257 filer og gir 0 avvik. Den tok 106,47 s i `just check`/`just ci`, og V10.2-testene tok 54,38 s.

**Bevis.** `cargo test -p varde-cli --test lexer_varde`: 1/1, 106,47 s. `cargo test -p varde-cli --test lexer_v10_2`: 6/6, 54,38 s. `just check` grønn. Full `just ci` grønn, inkludert 300 000 fuzz-inndata, benchmark (hash 1,25x, memory 1,29x, recursion 1,92x) og selvhosting. Se `docs/reports/v10.2.md`.

**Gjenstår.** Flyttallsoverflyt E0006 krever `f64`-avrunding og er utsatt til V10.3 sammen med verdikonverteringen (D77). Fuzzen er ikke dekningsstyrt, og katalogen er en håndholdt duplikat av Rust-kodene. V10.3 er ikke startet.

## V10.1b-ABI – Kompilator-ABI med `Kompileringsresultat` (D78)

**Hvorfor.** Clais upubliserte patch lot `kompilere` returnere prelude-`Result`, men hadde tre feil: `throws` ble ikke lenger avvist, den eldre `[UInt8]`-veien mistet sin `release`, og `Result` ble gjenkjent på navn. Oliver bestemte at ABI-en skal være en egen enum `Kompileringsresultat`, og at statuskodene 0/1/2 står fast. Patchen er bevart ordrett i grenen `wip/clai-result-abi` (commit `0e294c3`) og i en sikkerhetskopi utenfor repoet.

**Hva som ble gjort.** Testene ble skrevet først (13 av 18 feilet mot den gamle koden). `compiler_abi` i `lower_compiler.rs` verifiserer enumen etter struktur; tag og nyttelastforskyvning utledes av deklarasjonen, så `feil` kan stå først. `throws` og `async` avvises, prelude-`Result` avvises med en melding som siterer den påkrevde deklarasjonen, og `release` er tilbake i den eldre veien. Patchens frigjøring av forrige resultat/feil i starten av `varde_compile` er beholdt: uten den lekket også den gamle veien ett blokk per kall (testen viste `live` 3 mot 2).

**Funn underveis.** Rust-referansemodulen (`varde-selfhost`) tømte ikke den andre bufferen mellom kall, mens Varde-enheten tømmer begge. Etter Olivers valg tømmer nå også Rust-modulen begge bufferne ved kallstart (to linjer), konformanstesten sjekker det, og `docs/FOR-TINDR.md` er oppdatert.

**Bevis.** `compiler_unit`: 18/18. `just check` og full `just ci` grønne (exit 0). Se `docs/reports/v10.1b-abi.md`. V10.3 er ikke startet.

## AOT: caller-saved registre og shrink-wrapping (D80)
Hypotesen fra D79 ble prøvd før koding: et håndlagt frameless blad-prefiks tok `recursion` fra 49,3 til 35,1 µs. Implementert: flyktige registre (ARM64), frameless blad, og en spekulativ frameless tidlig utgang for funksjoner med kall. En første versjon ble *verre* (64 µs) av stakkbasert argumentflytting og fikk så parallell registerflytting. En ekte feil ble funnet av `errors.varde` (parameter brukt etter innledende kall lå i flyktig register) og er rettet med orakeltest. Release-SIGBUS i `jit`-testene var trampolinene som overskrev `x28`; rettet og bevist. `recursion`: 49,3 → 39,0 µs (1,86x → 1,47x median, maks 1,99x mot Rusts raskeste modus i 1 av 40). `just check` og `just ci` grønne. Se `docs/reports/aot-shrink-wrap.md`.

## AOT: sakte sti, målt kostnad og x86-64 (D81)
Oppgaven var å trimme den trege stien. Målt først: kompakt ramme og fjerning av blad-stiens stakksjekk ga ingenting, men én overflødig `mov w0, w0` på blad-stiens retur kostet 3,5 µs fordi den ligger på avhengighetskjeden. Gjort: C (ingen selvflytting av resultat i `x0`), A (entry-sjekken ut av den trege stien) og B (entry-testen én gang). `recursion` 39,1 til 35,1 µs; 1,47x til 1,32x median, maks 1,57x i 60 kjøringer. x86-64 undersøkt, ikke implementert. `just ci` grønn. Se `docs/reports/aot-slow-path.md`.

## x86-64: registerargumenter bak en inngangstunk (D82)
Olivers valg: behold den stakkbaserte inngangen utad og bruk registre internt. Trinn 1: tunk per funksjon, `Code.internal`. Trinn 2: intern registerkonvensjon, kallere sparer `rsi/rdi/r8/r9`. Trinn 3: de fire blir flyktige i fordeleren. Funnet underveis: en smal selvflytting må fortsatt nullutvide (`mov r32, r32`), siden en verdi før kom inn gjennom en 32-bits lasting; indirekte kall må gå gjennom tunken fordi tabellen bygges fra de eksterne inngangene; `memory.grow`-kroken kan ødelegge `r10` (eldre feil, ikke rettet). Mutasjonssjekker: seks endringer, hver felt av en navngitt test. Se `docs/reports/x86-d66.md`.

## x86-64: ABI-revisjon etter D82 (D83)
Spørsmål: kan en verdi i `r10` overleve `memory.grow`? Svar: nei, før rettelsen. Kroken er en System V-funksjon, koden lagret ingenting rundt den, og emulatoren lot registre stå urørt, så ingen test så det. Gjort: emulatoren overskriver nå caller-saved registre og SSE etter vertskall (de eksisterende testene er fortsatt grønne, så de dekket aldri tilfellet), tester skrevet først og sett feile (`Grow n=6` ga feil sum), så `r10` lagret rundt kroken. Bruddsjekker: uten rettelsen feiler to tester, uten `r10` i vertskallet feiler én, og uten klobringsmodellen i emulatoren består testene med feilen i koden (modellen trengs). Funn utenfor oppgaven, ikke rettet: stakken er ikke 16-byte justert ved eksterne kall (127 av 128). Se `docs/reports/x86-abi-audit.md`.

## x86-64: stabeljustering ved eksterne kall (D84)
Emulatoren sjekker nå selv at `rsp` er et multiplum av 16 før hvert kall ut av koden. Det feilet 3 abi-tester, 3 emu-tester og spesifikasjonskorpuset (grow). Årsaken er at justeringen avhenger av verten (antall pushede argumenter, ukjent justering) og av rammens geometri, og at Varde aldri justerte; det ene riktige kallet i målingen var tilfeldig (nestede rammer med motsatt paritet). Alternativer: statisk justering (invasivt, må endre alle stier som pusher), eller dynamisk rett før det eksterne kallet. Valgt: dynamisk (`call_external`, 30 byte). Nye tester skrevet først og sett feile (7 av 9), så rettet. Bruddsjekker: ingen justering ved vertskall, ingen ved kroken, uten `and`, uten gjenoppretting av `rsp`, og med emulatorens egen feil slått av (loggen fanger det likevel). Se `docs/reports/x86-abi-audit.md`.

## x86-64: nativ kjøring undersøkt (D85)
Maskinen er en Apple M5 (arm64). Ingen vei til nativ x86-64: Rosetta er ikke installert (og kan ikke installeres uten administrator), ingen x86-mål, ingen Docker/qemu, ingen CI. Derfor: bygd et nativt testverktøy (trampoline og vertsfunksjoner som maskinkode assemblert av LLVM, 8 tester som vises som ignorert her) og et statisk lag der LLVM dekoder alt vi genererer (263 663 instruksjoner, ingen ugyldige; 243 justerte eksterne kall; 118 indirekte). Bruddsjekker: uten justering feiler kallsjekken, en ugyldig byte feiler dekodingen, og en endret stubbkilde feiler byte-sammenligningen. Ingenting er kjørt nativt. Se `docs/reports/x86-native.md`.


## V10.3.0 – Grunnlinje, beslutninger og stage0-prober (D86–D91)
**Hvorfor.** Planen for V10.3 (`docs/milestones/v10.3.md`, revisjon 2) er godkjent av Oliver. Første delsteg skal gjøre om antakelsene om stage0 til tester før parserkoden skrives, og skrive ned beslutningene.

**Gjort.** D86 (arena med typede id-er), D87 (`throws`), D88 (tallverdier med bare heltall, bitmønster i AST-en), D89 (streng differensial), D90 (`lex_range`) og D91 (`Float(String)`/`UInt64(String)` rettes ikke i V10.3, svar på S1) står i `docs/decisions.md`. 22 små programmer i `tests/stage0/` kjøres av `crates/varde-cli/tests/stage0_v10_3.rs` (25 tester) på `varde-wasm` via mock-verten. Programmer som skal trappe, har en `// expect-trap:`-linje; de andre må frigjøre alt (`live == 0`). Fuel-målingene bruker en egen loggvert og leser instansens drivstoff. Ingen parserkode.

**Funn.** Alle B-egenskapene og A1–A11 holder. Nye tall: vanlig rekursjon 9 998/9 999 nivåer, rekursiv opprydding av enumverdier 4 998/4 999, og parserens hjelpekjede `dyp → nested → closure → with → closure` fem rammer per nivå (1 998/1 999). Ett closure-kall er én ramme. En arena med høyde 100 000 og typede id-er frigjøres flatt. `Float(String)` gir feil siste bit også for korte tekster (`"1e-10"`, `"5.2199351819093e1"`, `f64::MAX`), ikke bare lange som STUBS sa. `UInt64(String)` gir `nil` fra 2⁶³. Ordbokoppslag: 4x oppføringer gir 3,76x instruksjoner. `leggTil`: 2x tillegg gir 2,00x. En generert pakke på 12 filer og 8 016 linjer kompileres på 0,32 s. Tolken gjør 16,8 millioner instruksjoner/s i debug (A12 er målt, ikke avgjort). STUBS-linjen om «500–1000 nivåer» var utdatert og er rettet.

**Bruddsjekker.** En endret `.expected` (5050 → 5051), `call_depth_limit_ok` flyttet til 9 999, `recursive_drop_limit_trap` flyttet til 4 998 og en bevisst lekkasje (klasse som peker på seg selv) gir hver sin røde test. Alt ble tilbakestilt.

**Bevis.**
```text
running 25 tests
...
large package: 8016 lines in 12 files compiled in 0.32 s, 342550 bytes of wasm
append: 20 000 cost 6366699, 40 000 cost 12730035, ratio 2.00
dictionary: 400 lookups cost 2266533 (100 entries) and 8514498 (400 entries), ratio 3.76
throughput: 174490980 instructions in 10.39 s = 16.8 million/s (debug build)
test result: ok. 25 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.40s
```
`just check`: grønn, 166,7 s før og 179,0 s etter (stage0-binæren 10,6 s; grensen er 300 s). `just ci`: grønn, 296,8 s, med fuzz (300 000 inndata), benchmark (verste kjerne 1,33x Rust), langsomme tester, selvhosting og x86-dekoding. Testlisten (`cargo test --workspace -- --list`, også `--ignored`) gikk fra 464 til 489 navn; ingen fjernet. `cargo fmt --check`, `clippy -D warnings` og `varde fmt --check tests/stage0/*.varde` er rene.

**Gjenstår.** V10.3.1–V10.3.9. A12 (om differensialen holder tidsbudsjettet) avgjøres først med parseren (S3). Probene er ikke lagt til `varde fmt --check` i `just check` (`justfile` er ikke endret i 3.0).

## V10.3.1 – AST-skjema, dumpere, invariantsjekk og skjemalås (D92–D94)
**Hvorfor.** Parseren i Varde skal bygge en AST som V10.4 kan bruke uten omskriving, og differensialen mot Rust (D89) krever et kanonisk dumpformat som Varde og Rust skriver likt. Planen (§5, §8.2–8.4, §12) sier at skjemaet, dumperne og sammenligneren skal være bevist før det finnes parserkode.

**Gjort.** `compiler/ast.varde` er skjemaet: en arena med typede id-er (`ItemId`, `BlockId`, `ExprId`, `PatId`, `TypeId`) og noder bare for de fem Rust-typene som har eget spenn. `compiler/ast_dump.varde` er en iterativ dumper med egen oppgavestakk, og `compiler/ast_check.varde` sjekker invariantene I1–I8 i ett pass nedover. Rust-siden ligger i `crates/varde-cli/tests/support/`:
- `ast_dump.rs` er referansedumperen. Hver struct destruktureres med alle felt, og ingen match har `_`-armer.
- `ast_build.rs` gjør et Rust-tre om til Varde-kode som bygger samme arena.
- `corpus.rs` samler 302 kilder med nedre grenser per gruppe.
- `compare.rs` er sammenligneren med 11 avviksklasser.

Trekkuniverset (109 varianter, 183 trekk) leses mekanisk fra `ast.rs`, slik at en ny variant i Rust feiler testene til den er dekket.

**Funn.**
- **D93, stage0.** `self.xs.leggTil(x)` på et klassefelt kopierte hele tabellen ved hvert kall, fordi `take` beholdt feltets referanse. Profilering viste at AST-differensialen brukte 200 s, mest i dumperen. Rettingen er i `varde-ir`: feltet slipper referansen etter at argumentene er evaluert, og resultatet lagres rått tilbake. Den gjelder bare `leggTil`, `fjernSiste` og `fjernAlle` på ikke-svake tabellfelt. Den nye proben `class_field_mutation` gir samme utdata med gammel og ny kompilator. Differensialen tar nå 8,5 s, og `just check` gikk ned fra 179,0 til 169,7 s.
- **D92, spec.** Dekningstesten fant at `ItemKind::Compiler` manglet både fil i korpuset og produksjon i spec §3. Spec har fått `compiler_decl`, og `tests/parse/ok/compiler_unit.varde` er lagt til.
- **D94, invariant og nøsting.** Barnets spenn ligger alltid innenfor forelderens i Rust (0 unntak), så dette er nå invariant I8. Den dypeste verdinøstingen er 12 nivåer, ikke 7 som planen anslo.
- **S12, typede id-er.** De koster 1,30x instruksjoner mot rå `Int` i tolken. Det godtas.
- **To feil i egen kode, rettet underveis.** Den første innslutningsalgoritmen hoppet over postlinjer og ga 2 602 falske unntak. `ast_check.varde` sendte problemlisten som verdi inn i en hjelper, slik at funnene forsvant, siden tabeller er verdityper.

**Bruddsjekker.** Sammenligneren er testet med mutanter i alle 11 klasser, og hver klasse må ha minst 10. `check_ast` er testet med én korrupsjon per invariant. Med D93-patchen reversert (`git apply -R`) feiler `stage0_class_field_append_is_amortized`: programmet går tom for drivstoff (trap i `fuel_used`) etter 497 s. Med rettingen tilbake består begge klassefelt-testene på 1,85 s.

**Bevis.**
```text
universe: 183 features, 109 variants
deepest value nesting (12): Ast -> Node -> NodeKind -> Item -> ItemKind -> TypeDecl -> Member -> MemberKind -> FnDecl -> GenericParam -> Ident -> Span
379 names checked in both modes
corpus covers 183 of 183 features
88 errors fit their catalogue entry; mutants per class: {MissingError: 79, ExtraError: 302, WrongOrder: 13, WrongSpan: 79, WrongCode: 79, WrongArgument: 32, WrongSuggestion: 79, WrongText: 79, TreeStructure: 512, TreeValue: 302, TreeSpan: 256}
16356 trees, 1227109 nodes, 0 containment violations
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.61s

corpus: 302 sources [("examples", 22), ("tests/parse/ok", 108), ("tests/parse/err", 75), ("tests/run", 49), ("synthetic", 4), ("spec", 11), ("compiler", 7), ("std", 2), ("templates/app", 1), ("tests/stage0", 23)]
--- valid
--- I1
I1 item id 20 is outside [0, 15)
--- I2
I2 node 15 refers to id 16, which is not lower
I3 node 16 is referenced 0 times
--- I3-shared
I3 node 4 is referenced 2 times
--- I3-orphan
I3 node 15 is referenced 0 times
--- I4
I4 node 16 expects category expr at id 15 but finds type
--- I5
I5 error expression 8 at 47..49 is not an error token
--- I6
I6 node 16 has span 0..88 outside the source of 87 bytes
I6 node 15 has span 0..88 outside the source of 87 bytes
--- I7
I7 float 15 has the sign bit set
--- I8
I8 node 15 has span 5..6 outside its parent 16 at 0..2
part 0: 38 trees equal  (… del 1–7: 38, 38, 38, 38, 38, 37, 37)
every-variant: 5696 lines of Varde, compiled in 2.41 s, ran in 11.08 s
183 of 183 features dumped equal by Varde from 20 covering sources
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.77s

class field: 20 000 cost 10467074, 40 000 cost 20930270, ratio 2.00
typed ids: 20006399 instructions, raw Int: 15446536, ratio 1.30
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.90s
```
Ingen av driverne lekker minne (`live == 0`). `just ci` er grønn (exit 0, 5:00 totalt) med 300 000 fuzz-inndata, verste benchmark-kjerne 1,32x Rust, selvhosting og x86-dekoding (263 663 instruksjoner, ingen ugyldige). `just check` er grønn på 176,1 s. Den var 169,7 s før `ast_every_variant_is_dumped` ble lagt til, og 179,0 s etter V10.3.0. Testlisten (`cargo test --workspace -- --list`, også `--ignored`) gikk fra 489 til 510 navn, og ingen er fjernet. `cargo fmt --check` og `clippy -D warnings` er rene.

**Gjenstår.** V10.3.2–V10.3.9. Varde-siden for feillisten (`ERRORS`/`ERR`) kommer med parseren (V10.3.6). Andre `mut`-kall på klassefelt enn de tre innebygde er ikke rettet (STUBS).

## Dokumentasjon: veikart V10–V15 og IDE-plan (D95)
**Hvorfor.** Oliver ba om at hele den langsiktige planen skal stå i repoet, på et språk alle kan forstå, slik at en ny agent eller utvikler kan fortsette uten tidligere samtaler.

**Gjort.**
- `docs/ROADMAP.md` er ny. Den beskriver V10–V15 med «hva, hvorfor, mål, ferdig når og etterpå» for hver milepæl, merker alt som vedtatt, planlagt mål eller åpent spørsmål, og har en ordliste og et dokumentkart.
- `docs/IDE-ROADMAP.md` er ny og beskriver IDE 1.0–4.0.
- `docs/STATE.md` er skrevet om, så den er lett å lese, med «Ny her?» øverst. Utdaterte linjer i «Husk» er rettet: hvor repoet ligger, at `origin` finnes, at x86-64 er kjørt nativt i 8 tester, og tiden for `just ci`.
- `AGENTS.md` peker nå på ROADMAP i loopen. Den forbyr push uten at Oliver ber om det, og har fått §8 om dokumentasjon.
- `README.md`, `docs/milestones/v10.md` (status og V10.3-trinn), §20 i `docs/milestones/v10.3.md` (S6, S7 og S12 er avgjort) og x86-linjen i `docs/STUBS.md` er oppdatert.

Ingen kode er endret, og ingen tekniske krav for V11–V15 er funnet på.

## V10.3.2 (del 1) – Orakler for tallverdier
**Hvorfor.** Varde-parseren skal regne bitmønsteret til hvert flyttall selv, med bare heltall (D88). For å bevise det trengs fasit som ikke er laget med samme metode. Planens §7.6 krever tre uavhengige orakler, og at de stemmer med hverandre før Varde sammenlignes med dem.

**Gjort.**
- `crates/varde-cli/tests/support/decimal.rs` inneholder to orakler:
  - **O2** tar et bitmønster `b` og skriver fire tall: den eksakte desimalverdien, midtpunktet mot neste verdi, og to tall like over og like under midtpunktet. Den bruker bare heltall i base 10⁹. Forventet svar følger av avrundingsregelen (nærmeste verdi, og partall ved likhet).
  - **O3** er en fast liste med kjente verdier.
- `crates/varde-cli/tests/numbers_v10_3.rs` har tre tester:
  - `decimal_oracle_matches_rust_std`: O1 = O2;
  - `golden_values_match_both_oracles`: O1 = O3 = O2;
  - `rust_lexer_errors_are_sorted_by_start`: avgjør S8.

**Funn.** S9: Rusts `parse::<f64>` gir ∞ ved nøyaktig 2¹⁰²⁴ − 2⁹⁷⁰, slik IEEE krever. Midtpunktet mellom +0 og minste subnormal (2⁻¹⁰⁷⁵) blir +0. Den lengste literalen er 779 byte.

**Bruddsjekker.** To feil ble satt inn i O2 med vilje, og testen fanget begge:
- «velg alltid `b` ved likhet» feilet på midtpunktet ved `0x1`;
- «over midtpunktet er lik midtpunktet» feilet på `Above` ved `0x0`.
Fila ble tilbakestilt (`cmp` er lik).

**Bevis.**
```text
running 3 tests
18 golden values agree (O1 = O3 = O2)
12327 lexer runs, 774 errors, all sorted by start
2592 vectors agree (O1 = O2): {"Above": 648, "Below": 648, "Exact": 648, "Midpoint": 648}, 2 overflow, longest literal 779 bytes
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.14s
```
`cargo fmt --check` og `clippy -D warnings` er rene.

**Gjenstår.** `compiler/numbers.varde` og Varde-testene mot O1–O3, så tallpasset med E0006.

## V10.3.2 (del 2) – `numbers.varde`, E0006 i lexeren og feilgrensen (D96, D97)
**Hvorfor.** Parseren skal eie verdien til hvert tall (D77, D88). Verdien skal regnes i Varde med bare heltall og være bit for bit lik Rust, også ved feil.

**Gjort.**
- `compiler/numbers.varde`:
  - `int_value` gir `UInt64` for desimal, `0x`, `0b` og `0o`.
  - `float_value` gir `bits(UInt64)` eller `overflow`. Algoritmen er planens §7.3 med to forbedringer som ble målt:
    - limbvis divisjon (Knuths algoritme D) i stedet for divisjon bit for bit;
    - 10ᵏ = 5ᵏ·2ᵏ, der 2ᵏ legges i den binære eksponenten.
  - Faktorer opp til 2³⁸ (11 sifre eller 5¹⁶ om gangen) holder alle produkter under 2⁶².
- `Lexer.float_values` og `lex_values` (D96). `lex` er uendret.
- V10.2-lexerens egen E0126 er fjernet (D97), med regresjonstilfellet `synthetic/error_limit` i `lexer_varde`.
- `support/varde_driver.rs` er delt mellom `ast_varde` og `numbers_varde`. Det er flyttet kode, ikke endret oppførsel.
- `just parser-slow` er lagt til i `just ci`.

**Funn.**
1. Et tallpass etter lexeren gir feil antall feil når en fil har mer enn 50 feil, fordi Rust teller E0006 med i grensen. Derfor kom D96.
2. V10.2-lexeren la til E0126 selv, og det gjør ikke Rusts `lex_all`. Ingen fil i V10.2-korpuset hadde over 50 feil. Derfor kom D97.
3. Første versjon var riktig, men brukte 74 s per del. Etter de to forbedringene brukte den 14,7 s, med samme resultater.

**Bruddsjekker.** Tre bevisste feil ble satt inn i `numbers.varde`, og alle ble fanget:
- **M1:** likhet runder aldri opp. De faste verdiene (`19 0x…1` mot `0x…2`) og konstruksjonsdel 1 fanget den. Konstruksjonsdel 0 har ingen midtpunkter, fordi indeksen er 4p+1, og fanget den derfor ikke. Det er derfor flere deler kjøres.
- **M2:** tilbakeleggingen i divisjonen er fjernet. `numbers_nat_divide_is_exact` fanget den.
- **M3:** dobbel avrunding for subnormale tall. De faste verdiene fanget den.

I tillegg feilet `synthetic/error_limit` med den gamle E0126-oppførselen. Alle filer ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
cases per class: {"largest finite": 8, "normal": 7229, "overflow": 272, "smallest subnormal": 9, "subnormal": 98, "transition": 10, "underflow": 154, "zero": 6}
numbers_float_bits_match_construction_vectors_0..5: 432 of 2592 literals equal (each)
numbers_float_bits_match_rust_0..5: 862 of 5172 literals equal (each)
22 golden values equal
1216 integer literals equal
403 divisions exact, including the add-back case
lexer part 0..5: 56 sources equal (each)
Rust stops after the 51st error (E0006); without it, the next § is the 51st
test result: ok. 25 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 67.79s
lexer_varde: test result: ok. 1 passed (36.03 s); lexer_v10_2: test result: ok. 6 passed (45.07 s)
just parser-slow: test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 25 filtered out; finished in 107.98s
```
`just check` er grønn på 4:10. Testbinærene bruker til sammen 218 s, og `numbers_varde` står for 74,7 s av dem. Det er nær planens grense på 240 s (§13). Neste store Varde-test må derfor deles: en fast delmengde i `just check`, og resten i `just parser-slow`. `just ci` ble **ikke** fullført. Under kjøringen gikk maskinen på batteri med 4 % igjen og var sterkt strupet (load 73, 81 % CPU mot 321 % ellers). Da gikk `cargo test --workspace` over grensen på 300 s, og `just ci` stoppet med signal 14 i `numbers_varde`. Det er ikke en testfeil, men det viser at budsjettet i `just check` ikke tåler en tregere maskin. Steget committes med grønn `just check` og grønn `just parser-slow`. `just ci` må kjøres på nytt med strøm tilkoblet.

**Gjenstår.** V10.3.3–V10.3.9. Tokenet bærer fortsatt skrivemåten, så parseren regner verdien på nytt (STUBS). `lex_range` mangler.

## V10.3.3 (del 1) – tidsbudsjettet i `just check` (D98) og `lex_range` (D90)
**Hvorfor.** `just check` brukte 218 s av 240 s (§13), og `just ci` stoppet på en strupet maskin. Parseren i Varde trenger `lex_range` for å lese interpolasjoner (`"\(…)"`) slik Rust gjør.

**Gjort.**
- D98: `lexer_with_number_pass_matches_rust_lex_all` er delt. `just check` kjører err-filene, de syntetiske kildene, hver femte tallfil og de seks feilgrensetilfellene (delene `_0..5`). Resten av korpuset kjører i `just parser-slow` (nye `_rest_0..5`, `#[ignore]`). `lexer_sources_are_split_without_loss` teller delingen. Dumphjelperne er flyttet til `tests/support/lex_dump.rs`, uten endret oppførsel.
- `compiler/lexer.varde`: `run` kaller nå `run_range(0, slutt)`. `run_range(start, end)` har starttilstanden fra D90: BOM hoppes over bare når `start == 0`, og `Eof` står på `end`. `lex_range(source, start, end, norwegian)` bruker `float_values` (D96).
- `crates/varde-cli/tests/parser_core_varde.rs` (ny): `lex_range_matches_rust_0..3` sammenligner Varde med Rusts offentlige `lex_range` (første feil alene, ellers alle tokens, kommentarer og spenn med verdier). Tilfellene er:
  - hver interpolasjon i korpuset, også nøstede (samlet rekursivt med Rusts `lex_range`);
  - syntetiske interpolasjoner: flyttall som flyter over, ukjent tegn, blokkommentar, nøstede strenger, norsk modus, flerbytetegn og emoji, tom interpolasjon, bokstav etter tall;
  - direkte områder for det som ikke kan stå i en interpolasjon på én linje: linjekommentar til slutten og inne i en linjekommentar, `#språk`-direktiv fra filstart og fra en senere linje, uavsluttet streng, og BOM (start 0, start 3, start 7 og BOM midt i fila);
  - tilfeldige token-til-token-områder fra hver tiende korpusfil, i begge moduser.
- `lex_range_cases_cover_the_plan` sjekker at alle syntetiske tilfeller gir et område, at nøstede interpolasjoner finnes og at både feil og suksess er med.

**Funn.** Tre syntetiske interpolasjoner (linjekommentar, direktiv, uavsluttet indre streng) ga ingen interpolasjon i det hele tatt: en streng kan ikke krysse en linje, og den ytre skanneren parer anførselstegnene. Dekningstesten fanget det, og tilfellene ble gjort om til direkte områder. Ingen av dem ble fjernet.

**Bruddsjekker.** To bevisste feil i `run_range`, begge fanget:
- **M1:** BOM hoppes over uansett `start`. Først ble den *ikke* fanget, fordi ingen BOM-sak startet etter byte 3. Saken `later_in_bom_file` (start 7) ble lagt til og fanger den (`Varde: TOK|P:6c6574|3|6` mot `Rust: TOK|N:61|7|8`).
- **M2:** `end` ignoreres (lexer til filslutt). Fanget i alle fire deler (E0010 der Rust er ferdig).
`compiler/lexer.varde` ble tilbakestilt fra kopi etterpå.

**Bevis.**
```text
1022 ranges: 3 nested interpolations, 9 with an error
lex_range part 0: 256 ranges equal (104 sources)
lex_range part 1: 256 ranges equal (104 sources)
lex_range part 2: 255 ranges equal (99 sources)
lex_range part 3: 255 ranges equal (103 sources)
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.46s
just parser-slow (rest-delene + stort tallvolum): test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 26 filtered out; finished in 241.87s
timeout 1200 just check  583.43s user 5.43s system 282% cpu 3:28.38 total
exit=0
timeout 3000 just ci  2393.19s user 29.34s system 419% cpu 9:37.64 total
exit=0
```
Målinger (maskinen på strøm, batteriet 7–12 % og ladende): testbinærene i `just check` bruker til sammen 201 s (var 218 s). `numbers_varde` gikk fra 74,7 s til 34,9 s; `lex_range` kom til med 12,5 s. `just ci` er grønn på 9:38, lenger enn tidligere 5:00 fordi `just parser-slow` nå tar 242 s. Testlisten er 537 navn og 39 ignorerte. Ingen navn er fjernet: av de eksisterende testfilene er bare `numbers_varde.rs` endret, og alle dens gamle navn finnes fortsatt (sammenlignet mot `HEAD`). `cargo fmt --check` og `clippy -D warnings` er rene. Dette er også den nye kjøringen av `just ci` som manglet for `6c59005`.

**Gjenstår i V10.3.3.** E0100–E0128 i `compiler/diagnostics.varde` (`diagnostic_catalogue_matches_rust_catalogue`), `edit_distance` (`edit_distance_matches_rust`, ≥ 10 000 par) og `compiler/parser_core.varde` (`record`, `merge_errors` M1–M4, tilbakerulling, commit-punkt).

## V10.3.3 (del 2) – feilkatalogen E0100–E0128 i Varde
**Hvorfor.** Parseren i Varde skal gi de samme feilmeldingene som Rust, på engelsk og norsk, med flere argumenter per melding (planens §6). V10.2-katalogen var en håndskrevet kopi som bare dekket lexerkodene.

**Gjort.**
- `compiler/diagnostics.varde` har nå én tabell, `catalogue()`, med de 43 kodene Varde deler med Rusts `varde_syntax::messages`: E0001–E0014 og E0100–E0128. Den har også de 33 E0100-frasene (`expected_phrases()`).
- `message_text(code, lang, args)` fyller `{}` i malen med argumentene i rekkefølge, og et argument som mangler blir tomt, som i Rusts `lookup`. På norsk oversettes delen etter «expected» i E0100 gjennom frasetabellen. Siterte symboler (`',' or ')'`) får «eller», og ellers står delen urørt, som i Rusts `phrase`.
- `diagnostic_text` (V10.2) slår opp i den samme tabellen, så lexerkodene ikke lenger står to steder i Varde. Kodene E0020–E0026 (kildekonvolutten) finnes bare i Varde og er uendret.
- Ny test `diagnostic_catalogue_matches_rust_catalogue` i `parser_core_varde.rs`:
  - Tabellen er lik Rusts `catalogue()` for de 43 kodene, i samme rekkefølge, med samme engelske og norske mal. Det er ingen ekstra koder i Varde.
  - Alle 29 parserkodene E0100–E0128 finnes.
  - Frasene leses fra `messages.rs`, fordi Rusts frasetabell er privat. Hver frase bevises med Rusts offentlige `lookup`.
  - 134 ferdige meldinger: hver kode med og uten argumenter (æøå, emoji, kombinerende tegn), hver frase, siterte symboler, fraser som ikke oversettes, og E0122 med en frasetekst (bare E0100 oversetter). De sammenlignes mot Rusts `lookup`.
- Den gamle testen `diagnostic_catalogue_has_both_languages` er uendret og grønn.

**Funn.** «expected a type» leses av Rust som E0110, ikke E0100, fordi den mer spesifikke malen står først. Teksten er den samme. Parseren må lagre koden Rusts `lookup` gir, og testen teller slike tilfeller (1).

**Bruddsjekker.** Fire bevisste feil i `diagnostics.varde`, alle fanget:
- **M1:** lengdekravet for siterte symboler er fjernet;
- **M2:** argumentet oversettes for alle koder, ikke bare E0100;
- **M3:** et manglende argument blir «?» i stedet for tomt;
- **M4:** symbollister får «or» på norsk.
Fila ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
43 codes, 33 phrases and 134 messages equal (1 E0100 messages read as a more specific code)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 1.68s
timeout 1200 just check  511.67s user 3.88s system 277% cpu 3:05.69 total
exit=0
```
Testbinærene i `just check` bruker 183 s (grensen er 240 s). Det er én ny test og ingen fjernede. `varde fmt --check`, `cargo fmt --check` og `clippy -D warnings` er rene (del av `just check`).

**Gjenstår i V10.3.3.** `edit_distance` (`edit_distance_matches_rust`, ≥ 10 000 par) og `compiler/parser_core.varde` (`record`, `merge_errors` M1–M4, tilbakerulling, commit-punkt).

## V10.3.3 (del 3) – `edit_distance` i Varde
**Hvorfor.** Parseren foreslår rettinger ved skrivefeil («unknown word 'whiel'; did you mean 'while'?», E0123). Avstanden mellom ord må være lik Rusts, ellers gir Varde andre forslag.

**Gjort.**
- Ny fil `compiler/parser_core.varde` (planens §5, «parser_core.varde»). Den starter med:
  - `scalar_values`, som deler en streng i Unicode-tegn (skalarverdier);
  - `edit_distance`, «optimal string alignment»: innsetting, sletting og bytte koster 1, og det samme gjør å bytte om to naboer. Avstanden telles i tegn, ikke bytes.
- Ny test `edit_distance_matches_rust` i `parser_core_varde.rs`:
  - Venstre side: alle 40 engelske nøkkelord og alle norske alias, lest fra `lexer.rs` fordi tabellene er private. Hvert ord bekreftes som nøkkelord ved å lexe det. I tillegg 30 tilfeldige ord.
  - Høyre side: 40 navn fra korpuset, én variant med én feil per nøkkelord (ombytte, sletting, `æ` satt inn eller første tegn byttet med `ø`), 30 tilfeldige ord og den tomme strengen.
  - Tilfeldige ord trekkes fra bokstaver, æøå, kombinerende aksenter, emoji og kinesiske tegn.

**Funn.** Første versjon fylte hele tabellen og brukte 87 s på 38 955 par, mer enn tidsbudsjettet tåler. Målinger viste at tolken i testbygget bruker omtrent 9 µs per tillegg i en liste og 6 µs per oppslag. Ingen enkelt del var feil, det var antallet operasjoner. Endringene:
- Funksjonen holder nå bare tre rader av tabellen, og leser hvert tegn én gang per rad. Det halverte tiden per par.
- Testen bruker én variant per nøkkelord i stedet for fire. Det gir 15 330 par, over planens krav på 10 000.

**Bruddsjekker.** Tre bevisste feil i `parser_core.varde`, alle fanget:
- **M1:** regelen for ombytte er fjernet (`as`/`sa`: Varde 2, Rust 1);
- **M2:** avstanden telles i bytes, ikke tegn;
- **M3:** ombytte sjekker bare den ene halvdelen av betingelsen.
Fila ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
15330 pairs equal (105 x 146; 52 where a swap beats Levenshtein, 9022 with non-ASCII text)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 19.18s
timeout 1200 just check  529.10s user 4.02s system 269% cpu 3:17.58 total
exit=0
```
Testbinærene i `just check` bruker 189 s (grensen er 240 s). Det er én ny test og ingen fjernede.

**Gjenstår i V10.3.3.** Resten av `compiler/parser_core.varde`: `record`, `merge_errors` (M1–M4), tilbakerulling og commit-punkt, med enhetstester.

## V10.3.3 (del 4) – parserkjernen: `record`, M1–M4, tilbakerulling og E0010-forslaget (D99). V10.3.3 er ferdig
**Hvorfor.** Parseren trenger et felles grunnlag før grammatikken skrives:
- feil som registreres slik Rust gjør (P12 og grensen på 50);
- lexer- og parserfeil som slås sammen i samme rekkefølge som i Rust (M1–M4);
- en AST-arena som kan rulles tilbake når en enhet droppes (planens §5.6).

**Gjort.**
- `compiler/parser_core.varde`:
  - `ParseError` (kode, spenn, argumenter, valgfritt forslag) og `ParseFailure` (D87);
  - `Ctx` med `block`, `paren` og `arm`;
  - `class Parser` med feltene fra planens §4.2;
  - `record` (P12, `gave_up`, markøren hopper til `Eof`);
  - `add_node`, `mark`, `commit` og `rollback`, som ruller tilbake til `max(mark, commit_mark)`;
  - `line_index`, som teller linjer som Rusts `line_col`, med binærsøk over `line_starts_of` fra V10.2;
  - `merge_errors` (M1–M4), der M3 er en stabil innsettingssortering.
- `compiler/diagnostics.varde`: `Suggestion` (felles for lexer og parser).
- `compiler/lexer.varde`: `LexError.suggestion` (valgfritt). E0010 får Rusts forslag, `"` der skanningen stoppet (D99).
- `tests/support/lex_dump.rs`: forslaget skrives i dumpen på begge sider (`|SUG:start:slutt:hex`).
- Nye tester i `parser_core_varde.rs`:
  - `merge_errors_matches_rust_merge`: 114 tilfeldige feillister over 19 kilder, mot en avskrift av slutten på Rusts `parse_marked` som bruker Rusts `line_col` og Rusts stabile sortering;
  - `line_index_matches_rust_line_col`: hver posisjon i seks kilder, også forbi slutten;
  - `parser_core_record_and_rollback`.

**Funn.** Rusts E0010 har et forslag som V10.2-lexeren manglet. Ingen lexertest sammenlignet forslag, så hullet ble ikke sett før nå (D99).

**Bruddsjekker.** Ti bevisste feil, alle fanget:
- forslagets slutt flyttet én byte (fanget av lexer-med-verdier på `tests/parse/err/e_string_unclosed.varde`);
- ustabil sortering;
- ingen M2-filtrering;
- E0126 med spennet til feil nr. 50 i stedet for 51;
- ingen P12;
- tilbakerulling som ignorerer commit-punktet;
- `line_index` én linje feil;
- `gave_up` uten hopp til `Eof`.
Filene ble tilbakestilt og sjekket med `cmp`.

Begrensning: `merge_errors` er her sammenlignet med en avskrift av Rust-koden, ikke med Rust-parserens egen feilliste. Det kan ikke gjøres før Varde-parseren finnes. Beviset mot den ekte feillisten kommer med korpusdifferensialen fra V10.3.4 (planens §12).

**Bevis.**
```text
114 merges equal over 19 sources (69 drop parser errors on a lexer error's line, 34 cut at 50 with E0126, 73 with equal starts)
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 3.50s
timeout 1200 just check  546.93s user 3.90s system 284% cpu 3:13.47 total
exit=0
timeout 3000 just ci  2171.87s user 15.86s system 415% cpu 8:46.26 total
exit=0
```
Testbinærene i `just check` bruker 190 s (grensen er 240 s). `just ci` kjørte fuzz med 300 000 inndata, benchmark, `parser-slow`, selvhosting og x86-dekoding, alt grønt. Testlisten er 542 navn og 39 ignorerte. Det er 5 nye vanlige navn siden V10.3.3 del 1 (537), og ingen er fjernet.

**V10.3.3 er ferdig.** Alle akseptansetestene i planens §12 er grønne: `lex_range_matches_rust`, `diagnostic_catalogue_matches_rust_catalogue`, `edit_distance_matches_rust`, enhetstestene for `record`, M1–M4, tilbakerulling og commit-punkt, og V10.2-testene er uendret og grønne.

## Lisensen er VTL 1.0 (D100)
**Hvorfor.** Oliver byttet `LICENSE` til VTL 1.0, en proprietær lisens felles for Varde og Tindr OS, «for å gjøre den mer egnet for produktene». Resten av repoet sa fortsatt Apache-2.0: `AGENTS.md` §6, `README.md`, `Cargo.toml` og SPDX-linjen i hver fil.

**Gjort.**
- SPDX-linjen er byttet til `LicenseRef-VTL-1.0` i 828 sporede filer. Kode og innhold er ellers uendret; to testfiler er formatert på nytt av `cargo fmt` fordi strenglitteralene ble lengre.
- `Cargo.toml` har `license = "LicenseRef-VTL-1.0"`.
- `AGENTS.md` §6, `README.md` §12, `docs/third-party.md` og `docs/FOR-TINDR.md` er oppdatert.
- D100 forklarer unntakene: `tests/spec/` (tredjepart, Apache-2.0), taggene `v0`–`v9` (forblir Apache-2.0, VTL §26.2) og app-malen `templates/app/` (Apache-2.0, så nye apper ikke starter med Vardes lisenslinje).
- Selve lisensteksten er ikke endret. D100 nevner en mulig skrivefeil i kontaktadressen.

**Bevis.**
```text
timeout 1200 just check  552.22s user 31.58s system 241% cpu 4:01.58 total
exit=0
timeout 3000 just ci  1674.50s user 11.85s system 375% cpu 7:28.95 total
exit=0
```

## V10.3.4 (del 1) – markøren, grensene og koden til en melding
**Hvorfor.** Grammatikken i V10.3.4 bygger på Rust-parserens små hjelpefunksjoner. De må finnes i Varde og oppføre seg likt før uttrykk og setninger kan porteres én-til-én (planens §4.2).

**Gjort.**
- `compiler/parser_core.varde`, i `Parser`:
  - markøren: `peek`, `peek_at`, `at`, `word_at`, `at_ident`, `at_word`, `at_eof`, `nl`, `bump`, `eat`, `here`, `expect`, `ident`, `start`, `span_from` og `last_start`;
  - feil: `error(message)` og `error_at(span, message)`;
  - grensene: `nested` (100), `with`, `grow`, `measured` og `keep` (1000). Lagret tilstand gjenopprettes med `defer`, også når en feil kastes (D87).
- `compiler/diagnostics.varde`: `lookup_message` og `fit_template`, en port av Rusts `messages::lookup` og `fit`.

**Funn.** Rust lager en parserfeil som en engelsk melding og finner koden etterpå. `expect("{", "'{' to start the function body")` blir derfor E0117, ikke E0100. Varde gjør det samme, slik at koden alltid blir lik.

Første versjon av `lookup_message` brukte 30 s på 352 meldinger, fordi hver mal ble delt opp før prefikset ble sjekket. Nå sjekkes prefikset først, og testen tar 5,4 s.

**Nye tester** i `parser_core_varde.rs`:
- `lookup_message_matches_rust_lookup`: 352 meldinger mot Rusts `lookup`, med samme kode og samme engelske og norske tekst. Meldingene er alle strenglitteraler i `parser.rs`, alene og med «expected » foran, alle fylte maler, og meldinger som ikke passer noen mal. Alle 29 parserkodene nås.
- `keywords_start_with_ascii_letters`: grunnlaget for `word_at`.
- `parser_core_cursor_and_limits`: markøren steg for steg, med spenn fra Rusts lexer. Testen dekker også grensene 100 og 1000 og gjenopprettingen etter kast.

**Bruddsjekker.** Fire bevisste feil:
- midterste del av malen må slutte meldingen;
- dybdegrensen én for høy;
- `here` overser slutten av fila;
- `measured` gir ytre høyde.
Tre ble fanget med en gang. `here` ble først ikke fanget, fordi testkilden sluttet rett etter siste token. Kilden slutter nå med blanke linjer, og da fanges feilen. Filene ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
352 messages equal (44 codes)
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 5.54s
timeout 1200 just check  551.19s user 3.67s system 280% cpu 3:18.11 total
exit=0
```
Testbinærene i `just check` bruker 196 s (grensen er 240 s). Det er tre nye tester og ingen fjernede.

**Gjenstår i V10.3.4.** `list` og `sep`, så `compiler/parser_expr.varde` (uttrykk, typer, mønstre, blokker og setninger) og akseptansetestene i planens §12.

## V10.3.4 (del 2) – `sep`, `list` og `keyword_hint`
**Hvorfor.** Nesten alle grammatikkreglene bruker `list` (lister med komma) og `sep` (slutten av en setning). De lager også forslagene brukeren ser: `,`, lukkeparentes, `;`, `==` for `=` og «mente du …?».

**Gjort.**
- `compiler/parser_core.varde`, i `Parser`: `sep`, `keyword_hint`, `list` og `previous_index`. Alle er portert én-til-én fra Rust. Forslag settes i `ParseError.suggestion`.
- `compiler/lexer.varde`: nøkkelordlista og de norske aliasene er flyttet ut av `Lexer` til `english_keywords()` og `norwegian_aliases()`, slik at parseren kan bruke dem. Lexeren oppfører seg likt (V10.2-testene er grønne).
- Nye tester i `parser_core_varde.rs`:
  - `keyword_tables_match_rust`: tabellene er like Rusts, i samme rekkefølge. Rekkefølgen betyr noe, fordi `keyword_hint` velger det første nærmeste nøkkelordet.
  - `sep_and_keyword_hint_match_rust`: setningen `FØRST NESTE` i en funksjonskropp. Varde kaller `sep` ved `NESTE` og sammenlignes med Rusts første feil (kode, spenn, tekst, forslag). Ordene er nøkkelord, varianter med én feil, norske alias, kontekstuelle ord, tilfeldige ord, navn fra korpuset og faste par. Testen bruker bare tilfeller der Rust faktisk kommer til `sep`.
  - `list_matches_rust`: generiske parametre `fn f<LISTE>() {}` med bare navn, 36 lister, mot Rusts resultat.

**Bruddsjekker.** Seks bevisste feil, alle fanget til slutt:
- siste i stedet for første nærmeste nøkkelord;
- grense 2 også for korte ord;
- ingen `;`-forslag;
- aldri `,`-forslag;
- ingen `==`-hint;
- `vis` fjernet fra de kontekstuelle ordene.

Ikke alle ble fanget med en gang:
- `==`-hintet ble ikke fanget i første runde, fordi `A =>` leses som symbolet `=>`. Tilfellet `A = B` er lagt til.
- Å fjerne `case` fra de kontekstuelle ordene kan ikke observeres: av de kontekstuelle ordene er det bare `vis` (avstand 1 til `is`) som ligger innenfor grensen til et nøkkelord. Bruddet ble derfor gjort med `vis`, og det ble fanget.

Filen ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
230 statements equal (88 keyword hints, 137 with ';' suggested)
35 lists equal (19 with a suggestion)
timeout 1200 just check  577.02s user 3.57s system 295% cpu 3:16.59 total
exit=0
```
(Listetesten har nå 36 lister etter at `A = B` ble lagt til.) Testbinærene i `just check` bruker 194 s (grensen er 240 s). Det er tre nye tester og ingen fjernede.

**Gjenstår i V10.3.4.** `compiler/parser_expr.varde` (uttrykk, typer, mønstre, blokker og setninger) og akseptansetestene i planens §12.

## V10.3.4 (del 3) – typene i Varde
**Hvorfor.** Typene er den minste selvstendige delen av grammatikken: de brukes i `const`, `let`, parametre og `as`. Med dem på plass kan resten av kroppsgrammatikken bygges oppå.

**Gjort.**
- Ny fil `compiler/parser_expr.varde` med `extend Parser { … }` (D101): `ty`, `type_atom`, `member_name` og hjelperen `type_node`. De er portert én-til-én fra Rust (`parser.rs`, linje 1043–1120 og 1500). Hver type blir en `typeNode` i arenaen der Rust bygger `Type`. `(T)` gir `T` selv, uten egen node, som i Rust. Grensen er 8 `?` på én type.
- `compiler/ast_dump.varde`: `run_node`, som dumper én node med alt under seg. Den gamle `run` bruker samme løkke (`drain`).
- Ny testfil `crates/varde-cli/tests/parser_expr_varde.rs`. Hvert tilfelle er `const X: TYPE = 0`. Rust kjører `parse_all`; Varde starter en `Parser` ved typen, kjører `ty` og forventer `=`, slik Rusts `const_decl` gjør. Enten er begge type-dumpene like (Rusts referansedumper og Varde-dumperen), eller begge første feil (kode, spenn, tekst, forslag).
  - `written_types_match_rust` (i `just check`): 81 håndskrevne typer, også norsk modus og nestegrensen 98–101 for `[` og `(`.
  - `random_types_match_rust_0/1` (i `just parser-slow`, D98): 600 tilfeldige typer fra typegrammatikken, en del med ett slettet tegn eller én innsatt bit. `=` settes aldri inn, fordi typen da slutter der og Rust fortsetter inn i verdien, som Varde-driveren ikke leser ennå.
  - `type_cases_cover_the_parser` (bare Rust): de håndskrevne tilfellene gir hver typevariant og hver feilmelding fra `ty`, og de tilfeldige gir minst 200 trær og 150 feil.
- `justfile`: `parser-slow` kjører også de tilfeldige typene.

**Funn.**
- `blocking` er et nøkkelord i Varde, så Rusts variabelnavn `blocking` heter `is_blocking` i Varde.
- «expected a type name» kan ikke nås fra `ty`: løkka går bare videre når neste ord er et navn eller et reservert ord, og da lykkes `member_name`. Meldingen er derfor ikke krevd i dekningstesten. Den kan nås fra `.`-uttrykk og prøves der.
- Varde-lexeren bruker ca. 17 ms på en kilde på 25 byte i debug-tolken. Nøkkelordtabellene bygges på nytt for hvert ord (det har de gjort siden V10.2). Det er ikke en feil, men en kandidat når ytelsen tas i V10.6–V10.8.

**Bruddsjekker.** Ti bevisste feil i `parser_expr.varde`, alle fanget av de 81 håndskrevne typene alene:
- grensen 9 i stedet for 8;
- `?` med mellomrom foran godtatt;
- `??` telt som én;
- `(T)` blir tuppel;
- reserverte ord avvist etter `.`;
- `async blocking` godtatt;
- `:` i `[K: V]` byttet med `;`;
- `.` uten ord etter godtatt;
- `nested` fjernet;
- `<` byttet med `<<`.

Filen ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
81 written and 600 random type cases; random: 279 trees, 321 errors
types written: 81 types equal (40 trees, 41 errors)
types random0: 300 types equal (138 trees, 162 errors)
types random1: 300 types equal (141 trees, 159 errors)
timeout 900 just check  599.44s user 3.93s system 293% cpu 3:25.39 total
exit=0
timeout 400 cargo test --workspace -q  607.11s user 3.61s system 299% cpu 3:24.22 total
```
Testbinærene i `just check` bruker 204 s (grensen er 240 s). Med alle 681 typer i `just check` ble det 227 s; derfor delingen. Det er fire nye tester (to av dem ignorert i `just check`) og ingen fjernede.

**Gjenstår i V10.3.4.** Uttrykk, mønstre, blokker og setninger i `parser_expr.varde`, interpolasjon via `lex_range`, `const`-deklarasjonen og `parse_source`, og akseptansetestene i planens §12.

## V10.3.4 (del 4) – uttrykkskjeden i Varde
**Hvorfor.** Uttrykk er det meste av et program: regning, sammenligning, kall, medlemmer, lister og strenger med `\(…)`. Blokkformene (`if`, `match`, `do`, closures) bygger på dem og kommer i neste steg.

**Gjort.**
- `compiler/parser_expr.varde`, ny `extend Parser`-blokk, portert én-til-én fra Rust (`parser.rs`, linje 1320–1760):
  - `expr`, `binop` (som `BinOpInfo`), `binary`, `binary_chain` med `as`/`is`, presedens, høyde og forbudet mot kjedede sammenligninger;
  - `unary` med `try?`/`try!`, `postfix` og `postfix_step` (kall, etterfølgende closure, indeks, `.`/`?.`, tuppelfelt `a.0`, `!`), `call_args`;
  - `primary` og `primary_inner` (tall, flyttall, strenger, navn, `true`/`false`/`nil`/`self`, parentes, tupler, `.navn`), `array_or_dict` og `interpolation` via `lex_range`. Første lexerfeil i en interpolasjon, også E0006, blir en parserfeil som i Rust.
  - Der en Rust-closure har flere setninger, er kroppen en egen metode (`call_arg`, `primary_grown`, `array_or_dict_body`, `dict_pair`, `interpolation_body`), og `postfix_sibling` gjenoppretter høyden med `defer` (D87). Kontrollflyten er den samme.
  - Midlertidige stubber: `if_expr`, `match_expr`, `closure`, `block` og `pattern` feiler med «not ported yet». De står i `docs/STUBS.md` og fjernes i neste steg.
- `parser_expr_varde.rs` er gjort generell: et tilfelle er en type (`const X: T = 0`) eller et uttrykk (`const X = E`). For uttrykk kjører Varde `expr` og så `sep(false)`, slik Rusts filløkke gjør etter en deklarasjon.
  - `written_exprs_match_rust` (i `just check`): 206 håndskrevne uttrykk, også norsk modus.
  - `limit_exprs_match_rust` og `random_exprs_match_rust_0/1` (i `just parser-slow`): 24 tilfeller ved nestegrensen 100 og høydegrensen 1 000, og 600 tilfeldige uttrykk, en del med én slettet eller innsatt bit.
  - `expr_cases_cover_the_parser` (bare Rust): hver uttrykksvariant uten blokker, alle 8 unære og 21 binære operatorer, hver feilmelding fra kjeden og E0006 i en interpolasjon.
  - Tilfeller som har lexerfeil, en blokkform, eller der Rust går videre til en ny deklarasjon på neste linje, velges bort (`usable`).
  - Rust-siden kjører på en tråd med stor stakk (`corpus::big_stack`), fordi Rusts rekursive parser og dumper går tom for stakk på 1 000 ledd i debug.

**Bruddsjekker.** 18 bevisste feil i uttrykkskjeden, prøvd mot de 206 håndskrevne. 17 ble fanget, blant annet feil presedens, feil assosiativitet for `??`, kjedede områder tillatt, `>>` med mellomrom, `try ?`, tuppelfelt etter `?.`, `(a,)` som parentes, `!` med mellomrom, interpolasjon som ikke må slutte, lexerfeil i interpolasjon ignorert, `as ?`, navngitte argumenter, `[:` uten `]` og `.` på ny linje. Den 18. (`min > 11` byttet med `min > 12` for `as`) er ekvivalent: `min` er aldri over 11 i Rust (høyeste presedens er 10, pluss 1), så grenen kan ikke nås. Filen ble tilbakestilt og sjekket med `cmp`.

**Bevis.**
```text
exprs_written: 206 cases equal (147 trees, 59 errors)
exprs_random0: 300 cases equal (144 trees, 156 errors)
exprs_random1: 300 cases equal (147 trees, 153 errors)
exprs_limits: 24 cases equal (13 trees, 11 errors)
types_written: 81 cases equal (40 trees, 41 errors)
230 written and 600 random expressions; random: 291 trees, 309 errors
timeout 900 just check  610.80s user 3.95s system 288% cpu 3:33.11 total
exit=0
timeout 400 cargo test --workspace -q  594.52s user 2.72s system 297% cpu 3:20.74 total
exit=0
```
Testbinærene i `just check` bruker 201 s (grensen er 240 s). Alle de håndskrevne 206 kjøres på 4,4 s; grensetilfellene (1 000 ledd) tar over 2 minutter i tolken og ligger derfor i `just parser-slow`. Fem nye tester (tre ignorert i `just check`), ingen fjernet.

**Oliver (6. desember):** Varde skal være veldig raskt, og fartsarbeidet kommer når V10 er ferdig (D102, `docs/ROADMAP.md`). Trege steder som er funnet så langt, står i D102.

**Gjenstår i V10.3.4.** Blokkformene (`if`, `match`, `do`, closures), blokker, setninger og mønstre i stedet for stubbene; `const`-deklarasjonen og `parse_source`; akseptansetestene i planens §12.

## V10.3.4 (del 5) – blokker, setninger, mønstre og blokkformene
**Hvorfor.** Med blokker og setninger kan Varde-parseren lese kroppen til en funksjon. `if`, `match`, `do` og closures er uttrykk som inneholder blokker, og mønstre brukes i `let`, `for`, `match` og `catch`. Her gjenoppretter parseren også etter feil: en setning som feiler, droppes, og resten av blokken leses videre (P3).

**Gjort.**
- `compiler/parser_expr.varde`: de fem stubbene er erstattet med ekte kode, portert én-til-én fra Rust:
  - `block`, `stmts`, `stmts_inner` (med P3, P5, P6 og P7), `stmt` (alle setningene, også `for x i xs` i norsk modus), `cond_expr` og `conds`;
  - `if_expr` (kjeden leses i en løkke og lenkes etterpå, som i Rust), `match_expr`, `closure` og `closure_head`;
  - `pattern`, `pattern_number`, `pattern_kind` og `pattern_args`;
  - hjelperne `skip_statement`, `track_bracket`, `at_declaration`, `at_unit`, `missing_colon` og `is_keyword_hint`.
- D103: `(x)` som mønster fjerner den indre noden, og et closure-hode som ikke brukes, rulles tilbake. `is_keyword_hint` sjekker kodene E0122/E0123.
- `docs/STUBS.md`: stubb-raden er fjernet.
- Testene i `parser_expr_varde.rs` sammenligner nå **hele feillisten**, ikke bare første feil. Varde registrerer feilen fra konstanten eller fra `sep` med `record`, slik Rusts filløkke gjør, og sorterer med `merge_errors` (Rust sorterer også til slutt). Når konstanten beholdes, bygger driveren `const`-elementet og kjører `check_ast` (invariantene I1–I8) på hele arenaen. Foreldreløse noder vises da som `INVARIANT …` og gir rødt.
  - `written_blocks_match_rust` (i `just check`): 163 håndskrevne tilfeller med `if`, `match`, `do`, closures, alle setninger og mønstre, gjenoppretting og feil.
  - `block_cases_cover_the_parser`: hver setning, betingelse, mønstervariant og blokkform, og hver feilmelding fra disse funksjonene som Rust kan gi.
  - Grensetilfellene har fått seks blokkformer. Grensen finnes fra Rust med halvering (`first_refused`), og testen prøver størrelsen rett under og den første som avvises.
  - `random_blocks_match_rust_0/1` (i `just parser-slow`): 400 tilfeldige closures med setninger, mønstre og blokkformer, en del med én slettet eller innsatt bit.

**Funn.**
- Rust sorterer feillisten til slutt. Feil fra en indre blokk registreres før feilen til setningen rundt, men listen kommer ut sortert etter posisjon.
- `skip_statement` starter der feilen skjedde, ikke ved setningens start. En parentes som allerede er lest, teller derfor ikke; bare klammer åpnet etter feilen gjør at linjeskift hoppes over.
- Feilmeldinger fra closure-hodet («expected a parameter name») og `expected 'if'` kan ikke nås: Rust kaster feilen fra et hode som ikke er et hode, og `if`-kjeden har alltid minst ett ledd.

**Bruddsjekker.** 23 bevisste feil i blokkoden. 22 ble fanget til slutt:
- I første runde overlevde seks. To av dem (ingen tilbakerulling av en droppet setning eller av closure-hodet) ga foreldreløse noder som dumpen ikke viser. Derfor kjører driveren nå `check_ast`, og begge fanges.
- Tre trengte nye tilfeller: `for x i xs` i engelsk modus, `=` på ny linje etter en betingelse, og en klamme åpnet etter feilen før et linjeskift.
- `grow(2)` → `grow(1)` fanges av grensetestene.
- Den siste (P6: blokken avsluttes før en ny deklarasjon) kan ikke prøves med én konstant, fordi Rust da leser en ekstra deklarasjon. Den prøves når filløkka og `parse_source` er portert.

Filen ble tilbakestilt og sjekket med `cmp` etter hver runde.

**Bevis.**
```text
163 block cases
blocks_written: 163 cases equal (130 trees, 33 without a tree, 74 with errors)
blocks_random0: 200 cases equal (194 trees, 6 without a tree, 78 with errors)
blocks_random1: 200 cases equal (195 trees, 5 without a tree, 91 with errors)
exprs_written: 206 cases equal (153 trees, 53 without a tree, 59 with errors)
exprs_limits: 36 cases equal (23 trees, 13 without a tree, 17 with errors)
exprs_random0: 300 cases equal (165 trees, 135 without a tree, 156 with errors)
exprs_random1: 300 cases equal (164 trees, 136 without a tree, 153 with errors)
types_written: 81 cases equal (40 trees, 41 without a tree, 41 with errors)
types_random0: 300 cases equal (138 trees, 162 without a tree, 162 with errors)
types_random1: 300 cases equal (141 trees, 159 without a tree, 159 with errors)
timeout 900 just check  604.44s user 3.09s system 294% cpu 3:26.55 total
timeout 400 cargo test --workspace -q  610.62s user 2.72s system 298% cpu 3:25.56 total
timeout 1300 just parser-slow  1480.13s user 2.34s system 568% cpu 4:20.92 total
```
Alle tre er grønne (exit 0). Testbinærene i `just check` bruker 205 s (grensen er 240 s). Fire nye tester (to ignorert i `just check`), ingen fjernet.

**Gjenstår i V10.3.4.** `const`-deklarasjonen, filløkka og `parse_source` (lex, parser, M1–M4) med en feildump som Rusts, og så akseptansetestene i planens §12 på hele filer.

## V10.3.4 (del 6) – filløkka, `const` og `parse_source`; V10.3.4 ferdig
**Hvorfor.** Til nå ble Varde-parseren kalt med én konstant om gangen fra en testdriver. Nå leser den hele filer gjennom den ekte inngangen, `parse_source`: lexer, filløkke, feilsammenslåing (M1–M4) og tre. Det er det planens §12 krever for å kalle 3.4 ferdig.

**Gjort.**
- `compiler/parser_item.varde` (ny): Rusts `file`, `import` (heter `import_decl`, fordi `import` er et nøkkelord i Varde), `attrs`, `at_fn`, `skip_item`, `at_mistyped_declaration`, `at_item_start`, `item` og `const_decl`, portert én-til-én. Gjenopprettingen mellom deklarasjoner (P1, P5, P10) er med. De andre deklarasjonene (`fn`, `struct` osv.) er en midlertidig stubb som gir en feil Rust aldri gir; den står i `docs/STUBS.md` og fjernes i V10.3.5.
- `compiler/parse.varde` (ny): `parse_source(source) -> Parsed` (tre og hele feillisten) og `dump_errors` i samme format som Rusts referansedumper.
- Tilfellene fra del 3–5 er flyttet til `tests/support/body_cases.rs`, så både `parser_expr_varde.rs` og den nye testfilen bruker dem. Ingen tilfeller er endret eller fjernet.
- `crates/varde-cli/tests/parse_source_varde.rs` (ny): driveren kjører `parse_source` og skriver `dump_errors`, `dump_ast` og alle brudd på arenainvariantene (`check_ast`). Rust-siden er `dump_parse`. Hele dumpen må være lik linje for linje.
  - `parse_source_files_match_rust` (i `just check`): 50 håndskrevne filer. De dekker import med og uten feil, attributter, `pub`, P1 med parenteser og klammer, P5 med og uten nøkkelordhint, P6 (en `pub`-, `@`- eller `import`-linje i en blokk som ikke er lukket), P7, feilskrevne deklarasjoner, lexerfeil på samme linje som parserfeil (M2), over 50 feil (E0126, både fra parseren og fra lexeren), norsk modus, BOM, CRLF og semikolon.
  - `parse_body_corpus_matches_rust` (akseptanse, i `just parser-slow`): alle håndskrevne type-, uttrykks- og blokktilfeller som filer med 24 konstanter hver, pluss lexerfeil inne i uttrykk (P9). Det er 20 filer og 635 linjer, med og uten feil. `parse_body_corpus_sample_matches_rust` kjører hver fjerde fil av hver modus i `just check` (D98).
  - `float_overflow_in_interpolation_is_a_parse_error` (akseptanse): `"\(1e999)"` dropper konstanten med E0006 som parserfeil, mens `1e999` utenfor en streng er en lexerfeil og konstanten beholdes. Begge er sammenlignet med Rust.
  - `body_corpus_covers_body_variants` (akseptanse, planens utvidelse av `ast_variants_covered_by_corpus`): kroppskorpuset alene dekker alle 114 trekk av `ExprKind`, `PatternKind`, `TypeExpr`, `Stmt`, `UnOp`, `BinOp`, `AssignOp` og `Cond`, også valgfrie og boolske felt. Hver `Ctx` og hver presedensgrense er dekket av de samme tilfellene, se `expr_cases_cover_the_parser` og `block_cases_cover_the_parser` (del 4–5). Første kjøring manglet `ExprKind::Error`, som bare lages av lexerfeil, og derfor kom P9-tilfellene inn.
  - `parse_random_files_match_rust_0/1` (i `just parser-slow`): 800 tilfeldige konstanter som 34 filer (2 815 linjer).
- `justfile`: `parser-slow` kjører også `parse_source_varde -- --ignored`.
- D102: nytt målepunkt. Hele filer tar ca. 41 ms per linje i debug-tolken, mest i lexeren.

**Bruddsjekker.** 15 bevisste feil i filløkka og feilsammenslåingen:
- 10 ble fanget i første runde. Blant dem er manglende tilbakerulling (vises som `INVARIANT I3`), P6 i blokker (B6 fra del 5, som nå kan prøves), ingen avkorting ved 50 feil og parserfeil på en lexerlinje.
- Tre trengte nye filer: en `{` åpnet etter feilen (`skip_item` skal ikke stoppe inne i den), søppel etter en `import` som feiler, fulgt av en ny `import`, og en `pub`-linje etter en feil.
- Ustabil sortering i `merge_errors` endrer ingen fil. Ingen av 1 957 kilder (hele korpuset og alle kroppstilfeller) gir to feil med samme start etter P12. Enhetstesten `merge_errors_matches_rust_merge` fra V10.3.3 fanger den.
- Én er ekvivalent: uten hoppet etter et nøkkelordhint i `item_sep` leser filløkka ordet som en deklarasjon og gir samme hint på samme sted. P12 dropper det, og `skip_item` hopper like langt. Det gjelder Rust også.
- Én kan ikke prøves ennå: at `app`, `service` osv. starter en deklarasjon i `skip_item`. Varde-stubben gir da en annen feil enn Rust. Den prøves i V10.3.5.

Filene ble tilbakestilt etter hver runde (`git status` viser bare de nye filene).

**Bevis.**
```text
files: 50 files equal (225 lines, 149 errors)
body_sample: 6 files equal (198 lines, 60 errors)
float_overflow: 2 files equal (2 lines, 2 errors)
body corpus covers 114 of 114 body features
body: 20 files equal (635 lines, 203 errors)
random0: 17 files equal (1337 lines, 243 errors)
random1: 17 files equal (1478 lines, 230 errors)
timeout 400 cargo test --workspace -q  634.98s user 3.00s system 293% cpu 3:37.34 total
ws exit=0
timeout 1800 just parser-slow  1646.75s user 2.43s system 470% cpu 5:50.61 total
slow exit=0
timeout 900 just check  634.04s user 3.31s system 293% cpu 3:37.27 total
check exit=0
```
Testbinærene i `just check` bruker 217 s (grensen er 240 s). Sju nye tester (tre ignorert i `just check`), ingen fjernet.

**V10.3.4 er ferdig.** Alle akseptansetestene i planens §12 er grønne. Neste er V10.3.5: de andre deklarasjonene erstatter stubben i `parser_item.varde`.

## V10.3.5 – deklarasjoner, medlemmer og enheter; V10.3.5 ferdig
**Hvorfor.** Med deklarasjonene kan Varde-parseren lese hele programmer: funksjoner, typer, protokoller, utvidelser og enhetene `app`, `component`, `service` og `kompilator`. Det er siste del av grammatikken.

**Gjort.**
- `compiler/parser_item.varde`: Rusts `item` (hele), `unit`, `fn_decl`, `signature`, `param`, `generics`, `conforms`, `type_decl`, `members` og `member` (`parser.rs` 682–1042), portert én-til-én. Lukkingene Rust gir `list` og `with`, er egne metoder (`generic_param`, `case_field`, `members_body`; D101). Rusts `Body` er en streng. Protokollgrenen i `item` er metoden `protocol_decl`, og felt- og casegrenene i `member` er `field` og `case_line`. Stubben fra del 6 og raden i `docs/STUBS.md` er borte.
- D104: commit-punktet for enum-caser (P8) gjelder bare inne i kroppen. `members` setter `commit_mark` og `cases` tilbake når kroppen er ferdig, så en enum som droppes etter P1, ikke etterlater foreldreløse noder. Rusts `&mut Vec<Case>` er feltet `cases` på `Parser`.
- `parse_source_varde.rs`:
  - `parse_declaration_files_match_rust` (i `just check`): 64 håndskrevne filer med alle deklarasjoner, medlemmer og enheter, alle feilene deres og gjenopprettingen (P2, P4, P5, P6, P8, D104), på norsk og engelsk.
  - `declaration_files_cover_the_parser`: filene dekker alle 57 trekk i skjemaet utenfor kroppsgrammatikken og hver feilmelding fra deklarasjonsfunksjonene. To meldinger kan ikke nås, fordi Rust sjekker at neste token er et navn før kallet: «expected a name» og «expected a message name». Det står i testen.
  - `parse_ok_corpus_matches_rust_0..7` (akseptanse, i `just parser-slow`): hele ok-korpuset, 228 filer og 11 123 linjer, i åtte like store deler. Det omfatter ok-filene, eksemplene, kjøreprogrammene, spec-blokkene, `std/`, malen, stage0-probene og alle `compiler/*.varde`, også parserfilene selv. Treet er likt, det er ingen feil, og det er ingen brudd på invariantene. De syntetiske lexertilfellene med feil står utenfor; de hører til feilkorpuset i 3.6.
  - `parse_ok_corpus_sample_matches_rust` (i `just check`): den minste filen i hver gruppe og den minste norske (D98). `ok_corpus_has_every_group` sjekker at korpuset har hver gruppe, parserfilene og norsk modus, og at delene dekker korpuset én gang.

**Bruddsjekker.** 24 bevisste feil i deklarasjonene:
- 21 ble fanget i første runde.
- To trengte tre ledd i stedet for to: `T: A & B & C` og `: P, Q, R`.
- Den siste (hoppet etter et nøkkelordhint i `members`) trengte et hint på riktig sted.
- **Retting av del 6:** Rusts `sep` gir hintet for ordet *før* skilletegnet (`retrun x`), ikke for ordet etter. P5-tilfellene i del 6 (`const A = 1 retrun 2`) hadde derfor aldri et hint, og bruddet F2 er *ikke* ekvivalent, slik journalen for del 6 sier. Med `const A = retrun 2 3`, `import retrun a` og tilsvarende i kropper fanges både F2 og det nye bruddet. Hoppet i setningsløkka (del 5) ble prøvd på nytt og fanges av `hvis a { }`.
- Bruddet fra del 6 som måtte vente (enhetene i `at_item_start`), fanges nå.

Filene ble tilbakestilt og sjekket med `cmp` etter hver runde.

**Bevis.**
```text
declaration files cover 57 of 57 declaration features
body corpus covers 114 of 114 body features
ok corpus: 228 files, 11123 lines
decls: 64 files equal (353 lines, 136 errors)
files: 53 files equal (231 lines, 152 errors)
ok_sample: 9 files equal (261 lines, 0 errors)
body_sample: 6 files equal (198 lines, 60 errors)
float_overflow: 2 files equal (2 lines, 2 errors)
ok0: 20 files equal (1400 lines, 0 errors)
ok1: 24 files equal (1396 lines, 0 errors)
ok2: 30 files equal (1389 lines, 0 errors)
ok3: 31 files equal (1388 lines, 0 errors)
ok4: 30 files equal (1386 lines, 0 errors)
ok5: 31 files equal (1388 lines, 0 errors)
ok6: 31 files equal (1388 lines, 0 errors)
ok7: 31 files equal (1388 lines, 0 errors)
timeout 900 just check  666.86s user 3.32s system 300% cpu 3:43.38 total
check exit=0
timeout 400 cargo test --workspace -q  691.63s user 2.94s system 307% cpu 3:45.75 total
ws exit=0
timeout 1800 just parser-slow  2526.55s user 3.26s system 569% cpu 7:24.06 total
slow exit=0
```
Testbinærene i `just check` bruker 226 s (grensen er 240 s). Tolv nye tester (åtte ignorert i `just check`), ingen fjernet.

**V10.3.5 er ferdig.** Varde-parseren leser hele ok-korpuset, også seg selv, likt Rust. Neste er V10.3.6: hele feilkorpuset.

## V10.3.6 (del 1) – feilkorpuset, 211 nye negative filer og retting av strenglexingen
**Gjort.**
- `parse_source_varde.rs`: `parse_err_corpus_matches_rust_0..3` (i `just parser-slow`) og `parse_err_corpus_sample_matches_rust` (hver åttende fil, i `just check`). Alle filene i `tests/parse/err/` og de syntetiske lexertilfellene går gjennom `parse_source` og sammenlignes med Rusts `dump_parse`: hele feillisten og hele det delvise treet.
- 211 nye filer i `tests/parse/err/`, fordelt på kategoriene i planens §9. Alle har minst minimumstallet:
  - ufullstendige uttrykk 31, skilletegn 18, feilplasserte nøkkelord 24, skrivefeil 21;
  - typer 16, mønstre 14, strenger 14, delvise trær 12 (én per regel P1–P12);
  - gjenoppretting 16, grenser 19, tall 16, struktur 10.
  - Overskriftene (`// error:` og `// at:`) er hentet fra Rust-parseren og sjekkes av `parse_cases`.
  - Grensene er målt med Rust: parenteser og typer går til 99 nivåer og feiler ved 100. Blokker går til 49, mønstre i en blokk til 97, og strenger til 32. 1 000 ledd går, 1 001 feiler. Filer under en grense har en ekstra vanlig feil, så de er feilfiler; selve grensen vises i treet.
- **Tre avvik i V10.2-lexeren ble funnet og rettet (D105):** `0b2`/`0o9` (E0005 før E0007), interpolasjon over linjeskift, og første feil i en streng som skal avslutte hele strengen. Strenglexingen er skrevet om etter Rusts struktur.
- **Fart (D102 punkt 5):** lexeren slår opp symboler på bytene og bygger nøkkelordtabellene ved første ord. Lexertesten gikk fra 57 til 29 s.

**Bevis.**
```text
err_sample: 37 files equal (298 lines, 98 errors)
err0: 74 files equal (549 lines, 144 errors)
err1: 74 files equal (547 lines, 140 errors)
err2: 71 files equal (552 lines, 183 errors)
err3: 71 files equal (551 lines, 182 errors)
timeout 600 cargo test --workspace -q  ...  ws exit=0
```
Alle testene i arbeidsområdet er grønne etter endringene, også V10.2-lexertestene.

**Ikke ferdig: tidsbudsjettet.** Med de nye filene brukte testbinærene 264 s på strøm, over grensen på 240 s. Etter fartsrettingen kunne tiden ikke måles pålitelig, fordi laderen var koblet fra og batteriet var nesten tomt (prosessoren ble strupet; samme test varierte mellom 29 og 40 s). `just check` er derfor ikke kjørt i sin helhet etter siste endring. Neste runde må måle på strøm først.

Etterkontroll på commit `023e8d7` (på batteri, strupet prosessor):
```text
timeout 900 cargo test --workspace -q  1096.87s user 6.02s system 295% cpu 6:13.22 total
ws exit=0
```
Alle testene er grønne. Tiden kan ikke sammenlignes med budsjettet før den måles på strøm.

## V10.3.6 (del 2) – dekningstester, hintvarianter og tidsbudsjettet
**Gjort.**
- **`parser_error_sites_are_covered`** (`parse_source_varde.rs`):
  - Testen leser alle feilmeldingene fra kildeteksten til `parser.rs`. Det er argumentene til `expect`, `ident` og `member_name`, meldingene med egen parserkode, og `list`-meldingen for hver lukker.
  - Det gir 80 steder og 63 ulike meldinger. Hver melding må ha kode og norsk tekst, og hver kode E0101–E0128 i katalogen må ha et sted.
  - Testen krever at minst én fil i korpusene som sammenlignes med Varde utløser hver melding. Fire meldinger kan ikke nås; de står i testen med begrunnelse (D106).
  - Testen feiler hvis en av de fire likevel utløses, eller hvis stedet forsvinner.
- **`partial_rules_are_covered`:** hver regel P1–P12 har en fil i `tests/parse/err/` med hodelinjen `// partial: P<n>`. Testen sjekker også at Rusts delvise tre viser regelen, for eksempel at riktige deklarasjoner står igjen, antall setninger og bestemte feilkoder.
  - P12-fila viste ikke regelen og fikk nytt innhold. Det gamle innholdet ligger i `e_recover_open_paren_at_close.varde`.
  - `parse_cases` godtar nøkkelen `partial`.
- **`keyword_hint_matches_rust_on_edit_variants`** (`parser_core_varde.rs`):
  - Alle 75 nøkkelordene er med, og settet er 110 446 ord i begge modi (D106 punkt 2).
  - Hvert ord går gjennom Varde-parserens `keyword_hint` og sammenlignes med Rusts første feil for `ORD x`.
  - Hele settet er 8 deler i `just parser-slow`. Stikkprøven (1 760 ord) ligger i `just check`.
- **Fart (D106 punkt 1):** `varde-wasm` har `opt-level = 3` i dev-profilen. Ingen test er endret.
- `messages::phrases()` er nå offentlig, slik at testene kan lese frasetabellen.

**Bevis.**
```text
80 sites in parser.rs give 63 messages; 655 files trigger 59 of them (4 unreachable)
P1: e_partial_p1_item.varde ... P12: e_partial_p12_same_start.varde   (partial_rules_are_covered ok)
hint_sample: 1760 of 110446 variants, 805 hints (35 Norwegian keywords), equal
hint0: 13806 of 110446 variants, 6075 hints (5 Norwegian keywords), equal
... hint1–hint7 likt (8 × 13 805–13 806 ord)
test result: ok. 8 passed; 0 failed; ... finished in 133.73s
timeout 1200 just check  189.53s user 34.91s system 172% cpu 2:10.44 total
check exit=0
timeout 900 cargo test --workspace -q  133.23s user 3.04s system 191% cpu 1:11.32 total
ws exit=0
```
Tidene er målt på batteri. Testene i arbeidsområdet tok 71 s, mot 264 s på strøm før endringen. Grensen er 240 s.

**Mutasjonsprøver (alle fanget, så tilbakestilt):**
- En meldingstekst i `parser.rs` ble endret. Testen meldte da en melding uten kode eller norsk tekst.
- Den eneste fila for «expected '=' after the pattern in 'let'» ble flyttet bort. Testen meldte da at meldingen manglet fil.
- I Varde-`keyword_hint` ble `length <= 4` endret til `<= 3`. Stikkprøven ga da et avvik på ordet `asæx`.

**V10.3.6 er ferdig.** Neste er V10.3.7, full differensial.

Etterkontroll av `just parser-slow` på commit `5e315c9` (på batteri):
```text
timeout 1800 just parser-slow  1371.81s user 3.45s system 765% cpu 2:59.72 total
slow exit=0
```
Alle delene er grønne. Med den optimaliserte motoren tar hele kjøringen 3 min, mot 7 min 24 s før.

## V10.3.7 – full differensial, parseren leser seg selv, determinisme
**Gjort** (`parse_source_varde.rs`, alle i `just check`):
- `varde_parser_matches_rust_on_corpus_0..3`: hele det navngitte korpuset i planens §8.6 (519 kilder) går gjennom `parse_source` og sammenlignes med Rusts `dump_parse`: feil, tre og invarianter. `corpus_parts_cover_the_named_corpus` viser at de fire delene til sammen er hele korpuset, og at hver kilde er med én gang.
- `parser_corpus_has_minimum_counts` sjekker minstegrensene i `tests/support/corpus.rs`.
- `varde_parser_parses_the_compiler_itself`: alle 12 filene i `compiler/` (6 721 linjer, også `parse.varde` og de tre parserfilene) gir ingen feil og samme tre som i Rust.
- `parser_is_deterministic_0..3`: hver kilde parses, så en annen kilde, så den første på nytt. Hele arenaen sammenlignes linje for linje: feillisten, antall noder, og for hver node-id spennet, verdiene og id-ene til barna.

**Bevis.**
```text
examples: 22, tests/parse/ok: 108, tests/parse/err: 287, tests/run: 49, synthetic: 4,
spec: 11, compiler: 12, std: 2, templates/app: 1, tests/stage0: 23, total: 519
corpus0: 130 files equal (3376 lines, 192 errors)
corpus1: 129 files equal (3375 lines, 134 errors)
corpus2: 130 files equal (3374 lines, 236 errors)
corpus3: 130 files equal (3374 lines, 88 errors)
compiler: 12 files equal (6721 lines, 0 errors)
determinism0: 130 files, 25336 arena lines, the same twice
determinism1: 129 files, 25596 arena lines, the same twice
determinism2: 130 files, 24887 arena lines, the same twice
determinism3: 130 files, 27363 arena lines, the same twice
timeout 1200 just check  239.65s user 4.02s system 272% cpu 1:29.32 total
check exit=0
timeout 900 cargo test --workspace -q  240.70s user 3.52s system 277% cpu 1:27.85 total
ws exit=0
```
Tidene er målt på batteri. Testene i arbeidsområdet tar 88 s; grensen er 240 s.

**Mutasjonsprøve:** én linje i den andre arenaen ble endret. Testen meldte avvik i `compiler/lexer.varde` på linje 9904.

**V10.3.7 er ferdig.** Neste er V10.3.8, fuzzing og robusthet.

## V10.3.8 – fuzzing og robusthet
**Gjort.**
- **Mutanter i Varde** (`compiler/fuzz.varde`): `fuzz_mutant` gjør 1–3 endringer ved tokengrenser:
  - avkorting, sletting, duplisering og ombytting av tokens;
  - innsetting av symboler, nøkkelord i begge modi, `"`, `\`, NUL, emoji, kombinerende tegn, BOM og Unicode-mellomrom.
  - `parse_problems` sjekker invariantene i §10.2: høyst 51 feil, gyldige spenn, sorterte feil og `check_ast`.
  - Frøet og mutanten skrives ut før hver parsing.
- **Testene** (`parse_source_varde.rs`):
  - `parser_differential_fuzz_matches_rust_0..3`: 2 400 mutanter av 501 kilder (alle under 4 KiB) mot Rust, i `just parser-slow`.
  - `parser_differential_fuzz_sample_matches_rust`: 200 mutanter, i `just check`.
  - `parser_fuzz_is_deterministic_and_keeps_invariants`: 300 mutanter, kjørt to ganger.
  - `parser_depth_and_height_limits_match_rust`: dybde 99/100/101 for ti konstruksjoner og høyde 999/1000/1001 for fem.
  - `parser_survives_bombs`: dybde 10 000, kjeder på 100 000 ledd, en liste på 100 000 elementer, én linje på 1 MB og 10 000 feil, alle mot Rust. Den ligger i `just parser-slow`.
  - `parser_stack_use_at_max_depth_is_within_budget`: dybdebombene ved 100 og 101 kjøres under en hjelperekursjon som bruker alle unntatt 5 000 rammer. En kontrollkjøring med 50 ledige rammer stopper. Binærsøk måler parserens behov.
- **Fire avvik i V10.2-lexeren funnet av fuzzeren og rettet (D107):**
  - Unicode-mellomrom;
  - Unicode-bokstaver og -tall i navn (tabeller generert fra Rust, `compiler/unicode.varde`, Unicode 17.0.0);
  - E0014 bare for U+0300–U+036F, og kontrolltegn skrevet som `\u{..}`;
  - navnetegn hoppes over etter en tegnfeil.
  - Åtte nye korpusfiler viser tilfellene. `unicode_tables_are_generated_from_rust` og `unicode_lookup_matches_rust_at_every_boundary` vokter tabellene.
- **Bombene kjører hver for seg**, fire om gangen. Alle i én motorinstans gikk tom for minne (trap). Hver kjøring sjekker at alt minnet frigjøres.

**Bevis.**
```text
fuzz_sample: 200 mutants of 501 sources equal to Rust (198 changed, 189 with errors), no invariant broken
fuzz0: 600 mutants of 501 sources equal to Rust (592 changed, 568 with errors), no invariant broken
fuzz1: 600 mutants of 501 sources equal to Rust (597 changed, 567 with errors), no invariant broken
fuzz2: 600 mutants of 501 sources equal to Rust (596 changed, 575 with errors), no invariant broken
fuzz3: 600 mutants of 501 sources equal to Rust (594 changed, 580 with errors), no invariant broken
fuzz_det: 300 mutants, the same twice, no invariant broken
limits: 45 files equal (69 lines, 53 errors)
stack: 20 depth bombs equal under 4997 frames
the depth bombs need 1814 frames of the 5000 allowed
3196 boundary code points equal
BOMB depth_*_10000, height_*_100000, list_100000, line_1mb, errors_10000: ok (18 av 18)
timeout 1200 just check  310.22s user 5.03s system 304% cpu 1:43.60 total
check exit=0
timeout 900 cargo test --workspace -q  311.81s user 3.96s system 320% cpu 1:38.66 total
ws exit=0
timeout 1800 just parser-slow  2436.59s user 13.87s system 409% cpu 9:58.78 total
slow exit=0
```
Målt på strøm. Grensen for testene i arbeidsområdet er 240 s.

**Dekningsvern (§14):**
- Siden `3793bd7` (starten av V10.3.6 del 2) er 31 `#[test]` lagt til og 0 fjernet.
- `cargo test --workspace -- --list` gir nå 618 tester, og `--list --ignored` gir 74.
- Den eneste endringen i en eldre testfil er tre linjer i `parse_cases.rs` (D106 punkt 4).
- De første fuzzkjøringene fant avvik (U+2003, U+3000, U+0085 og `§truetrue`). De er rettet i lexeren, ikke i testene.

**Fart (D102 punkt 8):** dybdebombene på 10 000 nivåer tar opptil 120 s i Varde.

**V10.3.8 er ferdig.** Neste er V10.3.9: sluttkontrollen (`just ci`) og rapporten.

## V10.3.9 – gate: rettelser etter første karaktersetting

En fersk underagent kjørte testene selv og satte karakterer på utkastet til rapporten (commit `f9c41fb`). Oppgave 1–6 fikk 5, oppgave 7–9 fikk 4 og rapporten fikk 3. Alt under 4 skal rettes (AGENTS.md §3), og funnene bak 4-erne er også tatt:

- **Minstegrensene i korpuset er hevet** til dagens tall (`support/corpus.rs`): ok 110, err 293, compiler 13, stage0 23. Et korpus som krymper, gir nå rødt.
- **Nytt vern per kategori i §9:** `negative_files_meet_the_category_minimums` teller `e_<kategori>_`-filene og krever planens minstetall.
- **Avvik får klasse:** når `check()` finner et avvik, sier feilmeldingen nå hvilken klasse avviket har (`support/compare.rs`). `check_sections_are_classified` tester dette.
- **Flyttallsvernet dekker parseren:** `numbers_use_no_float` sjekker nå også `parser_core`, `parser_expr` og `parser_item`.
- **`merge_errors_matches_rust_merge` er dokumentert:** den sammenligner med en avskrift av flettingen i Rusts `parse_marked`, fordi den ikke er en egen funksjon. Den ekte flettingen sammenlignes ende til ende av korpus-, fuzz- og avkortingstestene.
- **Fuzzerens valg brukte de svake lave bitene i LCG-en.** `fuzz_pick(state, n)` bruker nå `(state / 65536) % n`, også i V10.2-fuzzen. Mutantene er derfor nye, og fuzztestene er kjørt på nytt.
- **Nye avkortingstester:** `parser_truncations_match_rust_0..7` kutter hver fil i `tests/parse/ok` og `tests/parse/err` etter hvert token og sammenligner med Rust (i `just parser-slow`).
- **Stakktesten** krever nå at et budsjett under 5 000 rammer faktisk passerte.

**Bevis** (på strøm, før commit):
```text
just check  299.65s user 17.14s system 309% cpu 1:42.23 total
check exit 0
just parser-slow  7900.07s user 15.67s system 835% cpu 15:47.94 total
slow exit 0
total: 528
compiler: 13 files equal (7059 lines, 0 errors)
.80 sites in parser.rs give 63 messages; 665 files trigger 59 of them (4 unreachable)
incomplete expressions: 31 (at least 25)   … structure: 12 (at least 8)
fuzz0: 600 mutants of 509 sources equal to Rust (597 changed, 573 with errors), no invariant broken
fuzz1: 600 mutants of 509 sources equal to Rust (596 changed, 566 with errors), no invariant broken
fuzz2: 600 mutants of 509 sources equal to Rust (598 changed, 582 with errors), no invariant broken
fuzz3: 600 mutants of 509 sources equal to Rust (596 changed, 575 with errors), no invariant broken
fuzz_sample: 200 mutants of 509 sources equal to Rust (199 changed, 193 with errors), no invariant broken
fuzz_det: 300 mutants, the same twice, no invariant broken
cut0..cut7: 23 750 avkortede filer like Rust (cut0: 2969 files equal (19100 lines, 7636 errors))
test result: ok. 56 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 940.14s
```
Med de nye mutantene fant fuzzen ingen nye avvik.

**Tid:** `parse_source_varde` tok 798 s i `just parser-slow`, nær grensen på 900 s. Grensen er hevet til 1 800 s (D102 punkt 9); ingen test er gjort mindre.

**Dekningsvern (§14):** `cargo test --workspace -- --list` gir 628 tester (før: 618), og `--list --ignored` gir 82 (før: 74). Ingen test er fjernet.
```text
timeout 3600 just ci  7946.49s user 28.57s system 705% cpu 18:51.05 total
ci exit 0
bench: worst kernel is 1.34x Rust, goal 2x
timeout 900 cargo test --release -q -p varde-aot  17.41s user 0.14s system 100% cpu 17.544 total
```

### V10.3.9 – karakterer og lukking av gaten

En ny fersk underagent kjørte `just check`, fuzz del 0, avkorting del 3, determinisme del 1, hint del 5 og stakktesten selv. Den fikk nøyaktig tallene i rapporten og satte inn to bevisste feil, som begge ble fanget. Karakterer: 3.0–3.8 fikk 5, 3.9 (rapporten) fikk 4. Ingenting under 4.

Små funn rettet før lukking:
- **E0127 manglet i de navngitte feilfilene.** Nye filer: `e_sep_field_missing_colon` og `e_sep_let_missing_colon`. Minstetallet for feilfiler er nå 295. Bevisst feil i forslaget (`":"` → `": "`): `corpus0`/`corpus1` feiler nå med `class: WrongSuggestion`. Fila er tilbakestilt.
- **Stakktesten:** kontrollkjøringen må nå stoppe av `call stack exhausted`, ikke av en hvilken som helst panikk.
- Tre doc-kommentarer som havnet på feil funksjon i `30939f5`, er flyttet tilbake.
- Rapporten sier at avkortingen bare gjelder ok- og err-filene. En løs «.» er fjernet fra utskriften.
- `STATE.md` er oppdatert, også tidene.

```text
just check  299.60s user 7.53s system 309% cpu 1:39.26 total
check exit 0
total: 530
cut0..cut7: 8 × 2971 files equal (23 768 avkortede filer)
fuzz0: 600 mutants of 511 sources equal to Rust (599 changed, 570 with errors), no invariant broken
test result: ok. 56 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 974.88s
just parser-slow  7490.14s user 18.00s system 828% cpu 15:05.85 total
slow exit 0
```

**V10.3 er ferdig.** Neste er V10.4: planen for typesjekken i Varde (`docs/milestones/v10.4.md`).

## V10.4 – plan for typesjekken i Varde

Oliver sa ja til å starte V10.4. Han minnet om at fart tas etter V10. Underveis føres trege steder bare opp i D102.

Undersøkelse av Rust-typesjekken (`crates/varde-types`, 5 575 linjer):
- `expr.rs` er størst (2 527 linjer).
- Laveringen i `varde-ir` bruker fire ting fra sjekken: `env.types`, deklarasjonsinfo (`ty_info`, `fn_info`, `decl`, `known`, `globals`), `resolved` og uttrykkstypene.
- Katalogen har 132 E1000-meldinger. `tests/check` har 114 ok-filer og 206 err-filer.

Beslutninger D108–D113:
- kanonisk dump av feil, typer, oppløsninger og deklarasjoner;
- id-er i opprettelsesrekkefølge;
- sorterte tabeller med samme nøkkel som Rust;
- biblioteket kommer inn som tekst;
- port funksjon for funksjon;
- målt stakkbudsjett.

Planen er `docs/milestones/v10.4.md`, med ti delsteg (4.0–4.9). Ingen kode er skrevet. Neste er V10.4.0: grunnlinje og stage0-prober.

## Varde speilet til GitLab (7. desember 2026)

Oliver ba om å få hele Varde pushet til et nytt repo i GitLab-gruppen Konfidensiell før V10.4 starter.
- Repoet `gitlab.com/konfidensiell/varde` er opprettet privat og tomt, uten README, så historikken kom med uendret.
- Mac-ens offentlige SSH-nøkkel er lagt inn på Olivers GitLab-konto som «MacBook Air (varde)»; den utløper 7. desember 2027.
- Remoten heter `gitlab`; `origin` (GitHub) er urørt.
- Pushet: 17 grener (`main`, `v0`–`v10`, `v8-hardening`, `v8.2`–`v8.5`, `wip/clai-result-abi`) og 15 tagger (`v0`–`v9`, `v8.1`–`v8.5`). Standardgrenen er `main`.
- `git ls-remote gitlab` gir de samme 32 commit-id-ene som lokalt (`ALL REFS MATCH: 32 refs`).
- De usporede `varde/` og `examples/varde.lock` er ikke committet og ble ikke med.

## V10.4.0 – grunnlinje og stage0-prober

**Inventar:** Rust-sjekken har 160 funksjoner og 132 E1000-meldinger (tabell i `docs/milestones/v10.4.md` §2.1.1).

**Nye prober:** `tests/stage0_v10_4/` (fire programmer) og `crates/varde-cli/tests/stage0_v10_4.rs` (14 tester). De ligger i en egen mappe, slik at V10.3-probene og listen deres er urørt.

**To hull i stage0 funnet og rettet** (`crates/varde-ir/src/lower.rs`):
- **D114, skriving i klassefelt:** `self.xs[i] = v` på et tabellfelt i en klasse kopierte hele tabellen ved hver skriving. Rettet på samme måte som D93: feltet gir fra seg referansen i `unique_at`, og resultatet legges tilbake rått. Tall per skriving (instruksjoner, 2 000 → 20 000 elementer):
  - element: før 31 120 → 491 931, nå 212 → 212;
  - struct i tabell (`self.decls[i].antall += 1`): før 175 177 → 1 931 987, nå 249 → 249;
  - tabell i struct i tabell (`.felt.leggTil`): før 175 431 → 1 932 241, nå 503 → 503.
- **D115, rekkefølge ved skriving til element:** `t.xs[2] = t.vokse()` mistet skrivingen. Adressen ble regnet før verdien, verdien flyttet tabellen, og skrivingen havnet i en frigjort blokk. Nå kjøres indekser, verdi og argumenter til muterende metoder først, og deretter regnes adressen ut uten Varde-kode imellom. `element_write_order` gir nå `verdi 43 ny43 v39` og `sammensatt 83 any83`; før ga den `c` og `a` (skrivingen gikk tapt). En verdi som tømmer tabellen, gir nå indeksfelle i stedet for skriving forbi slutten.
- `field_store_semantics` gir samme logg som stage0 før endringene, utenom den ene linja D115 retter (`… 3 49` → `… 53 49`), og ingenting lekker.

**Målinger for planen:**
- Rekursjon: én motorramme per Varde-kall, også med `throws`/`try`. Tre metoder per nivå gir 3 332 nivåer (D113).
- Sortert innsetting: nesten sorterte nøkler har forhold 1,19 (2 000 → 20 000), tilfeldige nøkler 8,39 (500 → 5 000). D110 er presisert.
- Kjente hull, låst av prober og ført i STUBS:
  - `==` på verdier med tabeller gir E0294;
  - Varde-`mut fn` på et klassefelt kopierer (forhold 8,01);
  - `mut fn`-kropp på et tabellelement (eksklusiv tilgang).

```text
local_store: 128 instructions per operation at 2000 elements, 128 at 20000 (ratio 1.00)
element_store: 217 instructions per operation at 2000 elements, 217 at 20000 (ratio 1.00)
nested_store: 254 instructions per operation at 2000 elements, 254 at 20000 (ratio 1.00)
nested_append: 508 instructions per operation at 2000 elements, 508 at 20000 (ratio 1.00)
recursion: 3332 levels of three calls, 3.00 frames per level
sorted_insert_in_order: 2473 instructions per operation at 2000 elements, 2950 at 20000 (ratio 1.19)
sorted_insert_random: 76944 instructions per operation at 500 elements, 645262 at 5000 (ratio 8.39)
mut_fn_on_field: 15416 instructions per operation at 500 elements, 123409 at 5000 (ratio 8.01)
just check  304.76s user 34.67s system 227% cpu 2:29.35 total
check exit 0
```
(Tallene for skriving er 4–5 instruksjoner høyere enn rett etter D114, fordi D115 holder verdien i en lokal variabel.)
```text
timeout 3600 just ci  8299.65s user 30.09s system 705% cpu 19:40.16 total
ci exit 0
bench: worst kernel is 1.34x Rust, goal 2x
just check  346.33s user 5.56s system 316% cpu 1:51.28 total
check exit 0
timeout 900 cargo test --release -q -p varde-aot  42.88s user 1.80s system 163% cpu 27.287 total
```
`just ci` (med `just parser-slow`) er grønn etter endringen i `varde-ir`, så parseren, lexeren, eksemplene og self-host-testene oppfører seg som før. **V10.4.0 er ferdig.** Neste er V10.4.1: kontrakt og dumper.

## V10.4.1 – Kontrakt og dumper (7. desember 2026)
**Hva:** Grunnlaget for å sammenligne Varde-typesjekken med Rust-typesjekken tegn for tegn (planens §4, D108, D116).
- **Rust-dumpen** (`crates/varde-cli/tests/support/type_dump.rs`) skriver seks seksjoner:
  - `ERRORS` og `STD_ERRORS` (samme linjer som parserdumpen);
  - `DECLS` (alle felt i `TypeInfo`, `FnInfo`, `ConstInfo` og generiske parametre);
  - `GLOBALS`, `TYPES` og `RES`.
  - Typer skrives med `#id` bak hvert deklarert navn (`Punkt#149`), slik at to typer med samme navn ikke ser like ut.
  - Typeargumentene i en oppløst funksjon sorteres på id, fordi Rust lagrer dem i rekkefølgen fra en `HashMap`.
- **Sammenligneren** (`type_compare.rs`) deler dumpen i seksjoner. Feilseksjonen klassifiseres som i V10.3, og resten får `StdError`, `WrongDecl`, `WrongType` eller `WrongResolution`.
- **Varde:** `compiler/diagnostics.varde` har fått resten av Rust-katalogen (154 oppføringer, generert fra `messages.rs` med et skript) og `lookup_full`, som slår opp i hele katalogen i Rusts rekkefølge. `compiler/type_dump.varde` skriver feilseksjonene.
- **Funn:**
  - Rust-sjekken gir bare koder i E1000–E1131 (og E0126) på korpuset.
  - Dumpen er lik mellom to kjøringer i samme prosess, så hash-rekkefølge påvirker ikke noe dumpen viser.
  - E1014 kan aldri vises med sin egen kode, fordi meldingen passer i E1013 først. Det er ført i D116, og Rust-katalogen er ikke endret.
- **Bevisste feil** i Varde-koden, satt inn og tatt bort igjen:
  - M1, én norsk tekst endret: fanget av begge testene.
  - M2, `lookup_full` bare over parserkatalogen: fanget (koden blir E0000).
  - M3, norsk tekst fra den lagrede koden i stedet for den oppslåtte: gir samme tekst, fordi det eneste tilfellet (E1014/E1013) har lik norsk tekst. Mutanten er ekvivalent.
  - M4, argumentene fra den lagrede koden: fanget av det syntetiske tilfellet `synthetic/captured`, som ble lagt til for dette.

```text
125 codes seen, 430 errors; codes outside E1000-E1131: []
513 files dumped {"check/err": 206, "check/ok": 114, "other": 193}: 1068 declarations, 9255 expression types, 1159 resolutions
hello world with the library: 150 declarations, 28 types, 5 resolutions
513 dumps; mutants per class: {MissingError: 266, ExtraError: 513, WrongOrder: 228, WrongSpan: 266, WrongCode: 266, WrongArgument: 237, WrongSuggestion: 266, WrongText: 532, StdError: 513, WrongDecl: 1154, WrongType: 1356, WrongResolution: 454}
513 files, twice, equal
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.79s
197 entries and 462 messages equal (3 messages read as an earlier entry's code)
785 checker errors written alike
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.75s
timeout 1800 just check  329.32s user 9.24s system 298% cpu 1:53.24 total
check exit 0
```
```text
timeout 2400 just parser-slow  9443.07s user 60.74s system 561% cpu 28:13.83 total
slow exit 0
```
`just parser-slow` er grønn med de to endrede filene (`diagnostics.varde` og nye `type_dump.varde`) i parserkorpuset. Den tok 28 min mot ca. 16 før, uten at noe annet kjørte samtidig; tiden føres opp under D102 hvis den holder seg. **V10.4.1 er ferdig.** Neste er V10.4.2: typer og tabeller.

## V10.4.2 – Typer og tabeller (7. desember 2026)
**Hva:** `compiler/types.varde` er en port av `ty.rs`: `Ty`, `FnTy`, interning med id-er i opprettelsesrekkefølge, `subst`, `has_vars` og `show`. `compiler/table.varde` har sorterte tabeller: `SpanTable` og `SpanInts` for nøkkelen `(fil, start, slutt)`, og `NameTable` for navn i byte-rekkefølge (D110).
- Interning bruker en nøkkeltekst per type, sortert med binærsøk, slik proben i 4.0 viste.
- `subst` lages som Rusts `HashMap<DeclId, TyId>`, men med lineært oppslag i to lister (`Subst`). Kartene er små.
- `show` tar navnelisten og et flagg for `#id` (D116).
- D109 er rettet: deklarasjons-id-ene sammenlignes direkte (D116).

**Tester** (`types_varde.rs`):
- `type_display_matches_rust`: 2 000 genererte operasjoner (alle typeslag, `tuple` som blir `()` når den er tom, substitusjoner og ny interning av kjente typer). Halvparten av valgene for `dict` og `subst` tar typer med generiske parametre, og halvparten av funksjonstypene gjenbruker formen til den forrige med nye flagg.
- `table_is_deterministic`: tabellene sammenlignet med Rusts `BTreeMap`, i begge innsettingsrekkefølger, med oppslag av nøkler som finnes og som mangler.

**Bevisste feil**, satt inn og tatt bort igjen:
- M1, `dict` substituerer verdien før nøkkelen: først ikke fanget. Generatoren laget sjelden en `dict` der begge sider endres. Den er gjort skarpere, og etter det fanges feilen.
- M2, ingen parentes rundt valgfri funksjonstype: fanget.
- M3, nøkkelen uten `throws`-flagget: først ikke fanget, av samme grunn som M1. Etter at generatoren ble skarpere, stopper driveren med trap, fordi id-ene sprikte og en id pekte utenfor tabellen.
- M4, spennrekkefølge med slutt før start: fanget.
- M5, `NameTable.insert` overskriver ikke: fanget.

**Fart:** `table_is_deterministic` bruker 17 s i tolken. 3 000 nøkler i tilfeldig rekkefølge koster O(n) flytting per innsetting, som målt i D110. I sjekken kommer nøklene nesten i rekkefølge. Føres under D102 om den blir et problem.

```text
2000 operations, 1191 types, equal ids and text
197 entries and 462 messages equal (3 messages read as an earlier entry's code)
785 checker errors written alike
3000 span inserts and 1500 name inserts, both orders equal to Rust's ordered maps
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 18.38s
timeout 1800 just check  355.88s user 4.92s system 275% cpu 2:11.11 total
check exit 0
```
```text
timeout 2400 just parser-slow  10011.21s user 25.06s system 678% cpu 24:38.60 total
slow exit 0
```
`just parser-slow` er grønn med de nye filene `types.varde` og `table.varde` i parserkorpuset. **V10.4.2 er ferdig.** Neste er V10.4.3: navn og deklarasjoner.

## V10.4.3 – Navn og deklarasjoner (7. desember 2026)
**Hva:** `compiler/env.varde` er en port av `env.rs`:
- fase 1 (`declare`): importer, elementer, generiske parametre, globale navn med alias, attributter fra biblioteket;
- fase 2 (`resolve`): signaturer, grenser, medlemmer, felt, caser, `uses`, visninger, `extend` med mottaker, og oppløsning av typenavn med forslag.

`declare_program` kjører de to første fasene i `check_program`, og `split_errors` sorterer og kutter feilene som Rust. `type_dump.varde` har fått `dump_env` med `DECLS`, `GLOBALS`, `TYPES` og `RES`.

**Hvordan Varde skiller seg fra Rust** (bare der Varde krever det):
- Deklarasjonene er klasseobjekter, så en signatur kan fylles inn etterpå, som med `&mut` i Rust.
- Visninger og `restart` husker hvilken fil de kommer fra. `extend` i brukerfila kan legge dem til en bibliotekstype, og AST-en er en arena per fil.
- Feltene `weak` og `comptime` heter `is_weak` og `is_comptime`, fordi de er nøkkelord.

**Rust-oraklet:** `env_phases` i `type_dump.rs` kjører `declare`/`resolve` via de offentlige `Env`-metodene. `KNOWN`-listen leses fra kildeteksten til `check.rs`, fordi den er privat.

**Bevisste feil** (8):
- Fanget med en gang: brukerens navn skjuler ikke biblioteket, dobbelsjekk etter innsetting, ingen mottaker for `extend [Int]`, grenser som godtar alt, bibliotekattributter tillatt i brukerkode, `weak` som overser `?`.
- Først ikke fanget: forslag til typenavn borte, og feil vinner ved likt forslag. Ingen kilde i korpuset har en ukjent type i en signatur. Tolv syntetiske kilder (`ENV_SYNTHETIC`) dekker nå forslag (også likt forslag), modulprefiks, antall typeargumenter, bibliotekattributter, doble medlemmer, `weak`-felt, `extend`, grenser, skygging og navn som ikke er typer. Etter det fanges begge.

**Lærdom om Varde-syntaks:**
- En linje som starter med `.` fortsetter forrige uttrykk. Et enum-tilfelle etter en `let` må derfor skrives med typenavnet foran (`Pending.pendingType(...)`).
- `import` kan ikke være et variabelnavn.

```text
526 sources: declaration phases equal to Rust
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 7.29s
timeout 1800 just check  456.60s user 5.58s system 345% cpu 2:13.91 total
check exit 0
```
```text
timeout 2400 just parser-slow  8916.43s user 22.55s system 822% cpu 18:06.96 total
slow exit 0
```
`just parser-slow` er grønn med `env.varde` i parserkorpuset. **V10.4.3 er ferdig.** Neste er V10.4.4: funksjonskropper og typeslutning.

## V10.4.4 – Kropper og unifisering (7. desember 2026)
**Hva:** `compiler/body.varde` er hele `body.rs`:
- skop og lokale navn;
- typeslutning: `fresh`, `resolve`, `occurs`, `unify`, `solve`, `fits`, `expect` og `conforms`;
- `record`, `resolution` og `finish`;
- blokker, alle setninger, tilordning og `check_mutable`.

**Testvalget (D117):** setningene sjekker uttrykk, og uttrykkene er 4.5. Derfor er den første delen av `expr.rs` portet nå, med de endelige funksjonene (`compiler/expr.varde`): literaler, navn, `self`, parenteser, tupler, lister, ordbøker, unære og binære operatorer, indeks, `!`, `if`, betingelser og alle mønstre. Kall, medlemmer, `.navn`, `as`, `is`, `match`, `do` og closures gir den interne feilen E9999 til de portes (`docs/STUBS.md`). `compiler/check.varde` har `self_type` og funksjonsdelen av `bodies` (`check_fn_body`).

**Hvordan Varde skiller seg fra Rust** (bare der Varde krever det):
- Skopene er tre flate lister med starten på hvert skop, i samme rekkefølge som Rust.
- Ukjente typer som ikke er løst, står som -1.
- `Ctx` heter `BodyCtx`, fordi parseren alt har en `Ctx`.
- Metodene i `expr.varde` ligger i `extend Body`, slik Rust har `impl Body` i to filer.

**Testen** `varde_bodies_match_rust_sample`:
- 400 genererte programmer (fast frø) med struct, klasse, enum, feiltype, generiske funksjoner, metoder og frie funksjoner. Kroppene bruker alle setningsformene og bare uttrykkene som er portet, og mange har feil med vilje.
- 12 håndskrevne kilder for meldinger som tilfeldige programmer sjelden når.
- Varde kjører `declare_program` og `check_fn_body` for hver funksjon i brukerfila. Rust kjører hele `check_program`. Dumpene må være like tegn for tegn.
- Testen krever at Rust gir alle 56 kodene denne delen kan gi, så dekningen ikke kan forsvinne uten at testen feiler.

**Bevisste feil** (13):
- Fanget med en gang (10): `Optional` passer ikke i `Optional`, byttede konverteringsforslag, avslutning (`Never`) oversett, skop ikke lukket, dobbeltnavn sjekket i alle skop, `self`-endring snudd, grensen for negative tall, smart cast fjernet, `finish` lar ukjente typer stå, løkke over tekst gir `String`.
- Først ikke fanget (3): occurs-sjekken fjernet (begge sider) og at valgfrie verdier er `Tekstbar`. Ingen program laget en type som inneholder seg selv, eller spurte om en valgfri verdi er tekst. Kildene `occurs` og `protocols` og typen `Tekstbar` i generatoren dekker det nå, og alle tre fanges. Uten occurs-sjekken blir typen uendelig, og Varde-kjøringen stopper.

```text
412 sources (0 generated programs did not parse, 10 stopped at 50 errors): bodies equal to Rust; 11383 errors with 58 codes, 27106 expression and pattern types
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 38.10s
timeout 1800 just check  690.80s user 6.11s system 454% cpu 2:33.32 total
```
```text
timeout 2400 just parser-slow  7925.92s user 16.71s system 817% cpu 16:11.23 total
slow exit 0
```
`just parser-slow` er grønn med `body.varde`, `expr.varde` og `check.varde` i parserkorpuset. **V10.4.4 er ferdig.** Neste er V10.4.5: resten av uttrykkene. Før den starter, må det avgjøres om delene av `check_program` fra 4.6 flyttes fram (se `docs/STATE.md`).

## V10.4.5 – Uttrykk og hele sjekken (7. desember 2026)
**Hva:** resten av typesjekken er portet fra Rust til Varde, funksjon for funksjon (D112, D118):
- `compiler/expr_call.varde` (ny): medlemmer (`member_expr`, `value_member`, `static_member`, `sealed`, `no_member`), `.navn` (`implicit_member`), `as` og `is` (`cast`, `is_protocol_value`), `comptime`-renhet (`comptime_pure`, `impure_name`, `impure_fn`, `mentions_handle`, `visit_exprs`) og kall (`call`, `callable`, `fn_callable`, `constructor`, `conversion`, `static_callable`, `arguments`, `check_bounds`, `argument`, `effects`). Det er samme Rust-fil som `expr.varde`, delt bare for størrelsen.
- `compiler/expr.varde`: `match_expr`, `do_expr`, `catch_pattern` og `closure`, og alle stubbene i `expr_inner` er byttet ut med de ekte portene. Å lese en egenskap kjører nå `effects` som i Rust.
- `compiler/exhaust.varde` (ny): hele `exhaust.rs` (`ctors`, `lower`, `witness`, `missing`).
- `compiler/check.varde`: `check_program`, `entries`, `initialisers`, typedelen av `bodies` (`check_type_body`), `sendable`, `requirements`, `self_containing` og `protocol_cycle`.
- `Env.ast_file`: en `vis`-blokk eller omstartsregel som en `extend` i brukerfila har lagt til en bibliotekstype, leses fra brukerfilas tre, mens feilene hører til typens fil, som i Rust.
- E9999 og `not_ported`/`unported` er fjernet (`docs/STUBS.md`).

**Hvordan Varde skiller seg fra Rust** (bare der Varde krever det):
- Rust lager et nytt `Expr::Ident` for `modul.f(...)`. Varde kan ikke legge noder til treet, så identifikatordelen av `callable` tar navnet og spennet (`callable_ident`).
- `visit_exprs` fyller en liste i stedet for å kalle en closure.
- `lower` og `missing` heter `exhaust_lower` og `exhaust_missing`, fordi de er metoder på `Body`.
- Mønstrene i `exhaust` er en rekursiv enum med lister (`ctorPat(index, subs: [Pat])`).

**Lærdom om Varde-syntaks:** `throws` er et nøkkelord og kan ikke være et variabelnavn, og `guard var` finnes ikke (bruk `guard let` og så `var`). Alt det nye kompilerte ellers med stage0 på første forsøk etter disse to rettingene.

**Testen** `varde_checker_matches_rust_on_check_ok` (D118):
- Alle 114 filene i `tests/check/ok`, uten filter. Varde kjører hele `check_program` og skriver `dump_env`; Rust kjører `check_program` og `dump_check`. Dumpene må være like tegn for tegn.
- Én fil sammenlignes også med bibliotekets del av dumpen. Da blir bibliotekets egne kropper, `vis`-blokker, feltstartverdier og konstanter sjekket i Varde og sammenlignet med Rust.
- 4 håndskrevne kilder (`CHECK_SYNTHETIC`) for veier filene ikke når (se under).
- Testen sjekker også at ingen `check/ok`-fil har feil i Rust.

**Bevisste feil** (19, i den nye koden):
- Fanget med en gang (15): `?.` gir ikke valgfri verdi, tuppelmedlem forskjøvet, generisk returtype ikke substituert, `match` gir alltid `()`, `do` tar ikke verdien fra `catch`, closure overser parametertyper fra konteksten, closureparametre ikke registrert, feltstartverdiens type ikke skrevet tilbake, konstantens type ikke skrevet tilbake, `vis` ikke sjekket, bibliotekets kropper hoppet over, omstartsregelen ikke sjekket, egenskapslesing ikke oppløst, statiske medlemmer av en type hoppet over, `initialisers` fjernet.
- Først ikke fanget (4): `.navn` der en valgfri verdi ventes, kall etter `?.` i en kjede, closure som overser ventet returtype, og to inngangspunkter. Ingen `check/ok`-fil bruker de tre første, og den siste er en feil. Fire håndskrevne kilder dekker dem nå, og alle fire fanges.

**Prøvekjøring av feilsiden:** med en midlertidig test (ikke committet) ga alle 206 filene i `tests/check/err` som parser, samme dump som Rust. 4.6 gjør det til en ekte test.

```text
119 sources (tests/check/ok, one also with the library, and 4 hand-written): whole check equal to Rust; 901 expression and pattern types in the check/ok files
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 3.31s
```
```text
412 sources (0 generated programs did not parse, 10 stopped at 50 errors): bodies equal to Rust; 11383 errors with 58 codes, 27106 expression and pattern types
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 36.46s
```
```text
timeout 1200 just check  795.83s user 6.09s system 470% cpu 2:50.54 total
check exit 0
```
```text
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 28 filtered out; finished in 896.26s
timeout 2400 just parser-slow  8192.76s user 25.86s system 753% cpu 18:11.16 total
slow exit 0
```
`just parser-slow` er grønn med `expr_call.varde` og `exhaust.varde` i parserkorpuset. En første `just check` som kjørte samtidig med `parser-slow`, nådde 300-sekundersgrensen for `cargo test` (signal 14); alene er den grønn. **V10.4.5 er ferdig.** Neste er V10.4.6: feilsiden.

## V10.4.6 – Feilsiden (7. desember 2026)
**Hva:** tre nye tester i `crates/varde-cli/tests/types_varde.rs` og 82 nye feilfiler i `tests/check/err/`. Varde-koden trengte ingen retting: sjekken fra 4.5 ga samme feilliste som Rust på alle filene med en gang.

**De nye feilfilene (D119):**
- 82 filer `e_<kategori>_<navn>.varde`: name 9, type 13, call 11, opt 9, match 9, cap 8, async 9, ui 5, svc 5, follow 4. Det er over minstetallene i planens §6.
- Hver fil ble skrevet med en tiltenkt feilkode. Et skript kjørte Rust-sjekken (`varde check`), krevde at første feil hadde den koden, og skrev `// error:` og `// at:` fra Rust. `follow`-filene må gi nøyaktig én feil.
- Fire ganger var hensikten min feil, ikke Rust. Å kalle en metode på et håndtaks typenavn (`Files.mappe(...)`) gir «not static» (E1051), ikke E1052, og E1030 gjelder bare innebygde typer. Disse ble rettet i filene. En fil (`e_type_implicit_member_unknown`) har E1115 som første feil; E1053, som den er laget for, kommer som feil nummer to, og testen sammenligner hele listen.

**Testene:**
- `varde_checker_matches_rust_on_check_err`: alle feilfilene som parser, hele dumpen (feilliste, argumenter, forslag, begge språk, typer og oppløsninger) lik Rust.
- `varde_checker_rejects_file_without_handle`: alle `capabilities`-filene i `tests/check/err`. Varde-sjekken må gi den første feilen overskriften lover, med samme kode, linje og kolonne, og hele dumpen må være lik Rust. Testen krever at filene for fil, nett, kamera og mikrofon er med, og at minst 5 avvises med E1052.
- `varde_checker_rejects_blocking_in_ui`: filene med regelen `blocking` og `views` eller `apps`. Alle må avvises med E1073 der overskriften sier.

**Bevisste feil** (28, i feilveiene):
- Fanget med en gang (21): async uten `await`, kast uten `try`, blokkerende closure-farge, tjenesteprivat for meldinger, `comptime` med håndtak, håndtak fra typenavn, `as` mellom urelaterte typer, hoppet argument, standardverdier telt som manglende, grenser ikke sjekket, `sendable` godtar klasser, `sendable` ser ikke i lister, krav med standardkropp krevd, andre inngangspunkt meldt ved det første, selvinneholdende klasser, bare første manglende tilfelle listet, arm med vakt teller som dekning, `catch` uten fang-alt, ukjent felttype godtatt, `uses` godtar struct, app uten `vis` godtatt.
- Først ikke fanget (7): `comptime spawn` godtatt, instansmetode brukt som verdi fra typenavn, `mut` i protokollkrav oversett, `.none` ikke lest som `nil`, feiltypene i E1092 usortert, for få closureparametre godtatt, `.navn` med ukjent type godtatt. Ingen fil brukte disse veiene. Syv nye filer dekker dem, og alle syv fanges nå.

```text
5 blocking calls in UI code rejected by the Varde checker as promised
119 sources (tests/check/ok, one also with the library, and 4 hand-written): whole check equal to Rust; 901 expression and pattern types in the check/ok files
27 capability files rejected by the Varde checker as promised (7 with E1052)
288 sources (tests/check/err): whole check equal to Rust; 355 errors with 125 codes
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 10.27s
```
```text
timeout 1200 just check  812.94s user 6.66s system 474% cpu 2:52.69 total
check exit=0
```
```text
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 28 filtered out; finished in 829.21s
timeout 2400 just parser-slow  8167.81s user 26.26s system 826% cpu 16:31.63 total
slow exit=0
```
`just parser-slow` er grønn med de 82 nye filene i parserkorpuset. **V10.4.6 er ferdig.** Neste er V10.4.7: full sammenligning med Rust på hele korpuset, kompilatoren som sjekker seg selv, og vaktene for minstetall og meldingsdekning.

## V10.4.7 – Full sammenligning, og kompilatoren sjekker seg selv (8. desember 2026)
**Hva:** sju nye akseptansetester (og to utvalg av dem) i `crates/varde-cli/tests/types_varde.rs`, 5 nye feilfiler, 12 genererte kilder, en ny `just types-slow` og en fartsretting av tabellen over uttrykkstyper (D120).

**Testene:**
- `varde_checker_matches_rust_on_corpus_0..3`: resten av korpuset (205 kilder: 22 eksempler, 49 `tests/run`, 110 `tests/parse/ok`, 12 fra spesifikasjonen og app-malen, 12 genererte) gir hele dumpen lik Rust.
- `type_corpus_meets_the_minimums`: minstetallene i §5, og at hver generert kilde når det den er laget for (50-feilsgrensen fra begge sider, E1094 for mange caser, ellers 0 feil).
- `varde_checker_checks_the_compiler_itself` (`just types-slow`) og utvalget `varde_checker_checks_compiler_sample` (`just check`).
- `checker_is_deterministic` (`just types-slow`) og utvalget `checker_is_deterministic_sample` (`just check`): kildene sjekkes to ganger i samme program, andre gang baklengs, og hver dump må være lik Rust begge gangene.
- `type_error_sites_are_covered`: hver melding fra E1000 og oppover utløses av minst én fil, eller står i `UNREACHABLE_TYPE_ERRORS` med grunn (E1014: leses som E1013, D116; E1106: lages av `varde_cli::check`, bare når biblioteket har feil).
- `negative_type_files_meet_the_category_minimums`: minstetallene i §6, og `follow`-filene gir nøyaktig én feil.

**Nye feilfiler:** dekningstesten fant 5 meldinger ingen fil utløste: E1046, E1083, E1098, E1099 og E1103. Fem nye filer (`e_opt_method_on_optional`, `e_call_label_on_function_value`, `e_match_case_of_other_enum`, `e_match_case_on_tuple`, `e_match_unknown_field_label`) ble laget som i 4.6, med koden bekreftet av Rust først. Varde ga samme svar på alle med en gang. 87 nye feilfiler i alt.

**Fartsfunnet (D120):** selvsjekken gikk først tom for drivstoff (10^11 instruksjoner). Med midlertidige tellere i Varde-koden (fjernet etterpå) viste det seg at tabellen over uttrykkstyper flyttet 41 846 633 oppføringer for 13 742 innsettinger. Kroppene sjekkes i deklarasjonsrekkefølge, og metodene kommer sist, så nye nøkler havner langt fra slutten av den sorterte lista. Tabellen har nå en sortert sidebuffer på høyst 256 nøkler som slås sammen med hovedlista. Innhold og rekkefølge er uendret, så ingen dump endret seg. Selvsjekken tar nå 65 s alene og ca. 105 s når de andre testene kjører samtidig. Ført i D102 (punkt 10).

**Oppdeling (§9):** selvsjekken og hele determinismetesten er merket `#[ignore]` og kjøres av `just types-slow` (med i `just ci`). Testfila tar ca. 50 s i `just check` (før: ca. 48 s).

**Bevisste feil** (`mutants47`, Varde-koden tilbakestilt etter hver):
- Fanget med en gang (5): `len()` slår ikke sammen bufferen, oppslaget ser ikke i bufferen, sammenslåingen tar feil nøkkel først, sammenslåingen mister siste nøkkel, og (vakten) fila som når E1103 skjult.
- Først ikke fanget (1): 50-feilsgrensen flyttet til 51. De genererte kildene hadde enten 50 feil eller mange flere. Den nye kilden `error_cap_one_over` (nøyaktig 51 feil) fanger den nå (`corpus_3` og `checker_is_deterministic`).
- Determinismetesten kan ikke få en bevisst feil i Varde-koden som «husker» noe mellom to sjekker, fordi Varde ikke har globale variabler; alt sjekken bruker, lages på nytt i `check_program`. Testen er likevel med, fordi den sammenligner begge gangene med Rust.

```text
CAUGHT Q1 len does not merge the buffer  failing: checker_is_deterministic, checker_is_deterministic_sample, table_is_deterministic, varde_checker_checks_compiler_sample, varde_checker_checks_the_compiler_itself, varde_checker_matches_rust_on_check_ok, varde_checker_matches_rust_on_corpus_0, varde_checker_matches_rust_on_corpus_1, varde_checker_matches_rust_on_corpus_2, varde_checker_matches_rust_on_corpus_3
CAUGHT Q2 lookup ignores the buffer  failing: (de samme 10)
CAUGHT Q3 merge takes the wrong key first  failing: table_is_deterministic, varde_checker_checks_compiler_sample, varde_checker_checks_the_compiler_itself, varde_checker_matches_rust_on_corpus_0, varde_checker_matches_rust_on_corpus_1, varde_checker_matches_rust_on_corpus_2, varde_checker_matches_rust_on_corpus_3
CAUGHT Q4 merge drops the last new key  failing: (de samme 10 som Q1)
MISSED Q5 error cap at 51  failing:
CAUGHT G1 file reaching E1103 hidden  failing: type_error_sites_are_covered
    checker messages no file triggers: ["E1103"]
(etter `error_cap_one_over`:)
CAUGHT Q5 error cap at 51  failing: checker_is_deterministic, varde_checker_matches_rust_on_corpus_3
```
```text
part 0 of 4: 52 sources, whole check equal to Rust
part 1 of 4: 51 sources, whole check equal to Rust
part 2 of 4: 51 sources, whole check equal to Rust
part 3 of 4: 51 sources, whole check equal to Rust
[("tests/check/ok", 114, 114), ("tests/check/err", 293, 266), ("examples", 22, 22), ("tests/run", 49, 49), ("tests/parse/ok", 110, 110), ("spec and app template", 12, 12), ("synthetic", 12, 10)]
87 new negative files, every category at or above its minimum
132 checker messages: 130 triggered by 612 files, 2 unreachable with a reason
compiler files ["table", "unicode", "numbers"], 834 lines: checked by the Varde checker with 0 errors, equal to Rust; 3434 expression and pattern types (12.8 s)
26 sources checked twice (forward, then in reverse) in one program: every dump equal to Rust's
```
```text
timeout 1200 just check  899.98s user 7.55s system 504% cpu 2:59.86 total
check exit=0
```
```text
156 sources checked twice (forward, then in reverse) in one program: every dump equal to Rust's
22 compiler files, 14392 lines: checked by the Varde checker with 0 errors, equal to Rust; 35789 expression and pattern types (71.6 s)
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 20 filtered out; finished in 71.78s
timeout 1200 just types-slow  101.38s user 0.41s system 141% cpu 1:11.88 total
types-slow exit=0
```
```text
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 28 filtered out; finished in 893.06s
timeout 2400 just parser-slow  8757.78s user 28.60s system 822% cpu 17:48.09 total
parser-slow exit=0
```
`just parser-slow` er grønn med den nye `table.varde` i parserkorpuset. **V10.4.7 er ferdig.** Neste er V10.4.8: fuzz og robusthet.

## V10.4.8 – Fuzz og robusthet (8. desember 2026)
**Hva:** typemutanter i `compiler/fuzz.varde` (`fuzz_type_mutant`), og fuzz-, bombe- og stakktester i `crates/varde-cli/tests/types_varde.rs` (D121). Ingen avvik ble funnet; Varde-sjekken trengte ingen retting.

**Testene:**
- `checker_differential_fuzz_matches_rust_0..7` (`just types-slow`) og utvalget `checker_differential_fuzz_sample_matches_rust` (`just check`): mutanter av 610 kilder. Mutanter som ikke parser, hoppes over, og Rust må også finne parsefeil i dem; resten må gi hele dumpen lik Rust. Hver del må sjekke minst 250 mutanter (til sammen 2 000), og `type_fuzz_parts_reach_the_minimum` vokter tallene.
- `checker_depth_and_height_limits_match_rust` (`just check`): 20 bomber, hver ved parserens grense (største størrelse som parser, der én mer ikke gjør det).
- `checker_survives_bombs` (`just types-slow`): 10 000 funksjoner, 10 000 feil, 10 000 lokale navn og 10 000 caser.
- `checker_stack_use_is_within_budget` (`just check`) og `checker_stack_need_is_measured` (`just types-slow`).

**Underveis:**
- Første kjøring av fuzzdelene feilet på min egen terskel (70 % må parse), ikke på et avvik: alle 2 076 sjekkede mutanter var like Rust. En prøve viste at nesten alle mutantene som ikke parser, kommer fra parserens endringer (1/8). Terskelen gjelder nå antallet sjekkede mutanter (minst 250 per del), og delene har 500 frø i stedet for 300.
- Bombene ved «dybde 100» og «høyde 1 000» parset ikke: en funksjonskropp og blokken i en closure teller som nivåer. Hver bombe lages nå i den største størrelsen som parser, og testen krever at én mer ikke parser (D121). En klasse med `init` finnes ikke i Varde; medlemsbomben ble en metodekjede.
- Stakktesten med halvering tok 345 s, så målingen er skilt ut i `checker_stack_need_is_measured` (`just types-slow`).
- De store bombene er trege (D102 punkt 11).

```text
type_fuzz_sample: 200 mutants of 610 sources: 135 checked and equal to Rust (131 changed, 125 with type errors), 65 skipped for parse errors
type_fuzz2: 500 mutants of 610 sources: 315 checked and equal to Rust (295 changed, 278 with type errors), 185 skipped for parse errors
type_fuzz7: 500 mutants of 610 sources: 311 checked and equal to Rust (280 changed, 264 with type errors), 189 skipped for parse errors
type_fuzz3: 500 mutants of 610 sources: 334 checked and equal to Rust (305 changed, 299 with type errors), 166 skipped for parse errors
type_fuzz1: 500 mutants of 610 sources: 317 checked and equal to Rust (293 changed, 269 with type errors), 183 skipped for parse errors
type_fuzz6: 500 mutants of 610 sources: 325 checked and equal to Rust (304 changed, 283 with type errors), 175 skipped for parse errors
type_fuzz5: 500 mutants of 610 sources: 332 checked and equal to Rust (310 changed, 291 with type errors), 168 skipped for parse errors
type_fuzz4: 500 mutants of 610 sources: 327 checked and equal to Rust (310 changed, 280 with type errors), 173 skipped for parse errors
["depth_paren_98", "depth_list_99", "depth_closure_49", "depth_unary_98", "depth_not_98", "depth_block_50", "depth_if_49", "depth_type_99", "depth_optional_type_8", "depth_pattern_97", "depth_interpolation_31", "height_plus_998", "height_concat_998", "height_and_998", "height_coalesce_99", "height_method_998", "height_call_998", "height_index_998", "height_else_if_995", "height_mixed_errors_1994"]
20 bombs at the depth limit and height 1 000: whole check equal to Rust
bomb_3: 19 lines of Varde, compiled in 0.45 s, ran in 24.54 s
bomb_0: 19 lines of Varde, compiled in 0.46 s, ran in 90.49 s
bomb_1: 19 lines of Varde, compiled in 0.47 s, ran in 152.79 s
bomb_2: 19 lines of Varde, compiled in 0.47 s, ran in 171.51 s
4 large bombs: whole check equal to Rust, no trap
check_stack: 79 lines of Varde, compiled in 0.45 s, ran in 41.40 s
check_stack: 20 bombs equal under 4997 frames
the bombs need 4002 frames of the 5000 allowed
```
```text
CAUGHT N1 '?.' result not optional  (8 of 9 fuzz tests fail)
CAUGHT N2 tuple member off by one  (9 of 9 fuzz tests fail)  sample
CAUGHT N4 call result: generic not substituted  (9 of 9 fuzz tests fail)  sample
CAUGHT N6 match result always void  (9 of 9 fuzz tests fail)  sample
CAUGHT N9 closure ignores context parameter types  (9 of 9 fuzz tests fail)  sample
CAUGHT P1 async call without await accepted  (9 of 9 fuzz tests fail)  sample
CAUGHT P9 as between unrelated types allowed  (7 of 9 fuzz tests fail)
CAUGHT P11 missing defaults counted as missing  (9 of 9 fuzz tests fail)  sample
CAUGHT P12 bounds not checked  (6 of 9 fuzz tests fail)  sample
MISSED P23 error-type candidates unsorted  (0 of 9 fuzz tests fail)
```
```text
156 sources checked twice (forward, then in reverse) in one program: every dump equal to Rust's
type_fuzz2: 500 mutants of 610 sources: 315 checked and equal to Rust (295 changed, 278 with type errors), 185 skipped for parse errors
type_fuzz7: 500 mutants of 610 sources: 311 checked and equal to Rust (280 changed, 264 with type errors), 189 skipped for parse errors
type_fuzz3: 500 mutants of 610 sources: 334 checked and equal to Rust (305 changed, 299 with type errors), 166 skipped for parse errors
type_fuzz1: 500 mutants of 610 sources: 317 checked and equal to Rust (293 changed, 269 with type errors), 183 skipped for parse errors
type_fuzz6: 500 mutants of 610 sources: 325 checked and equal to Rust (304 changed, 283 with type errors), 175 skipped for parse errors
type_fuzz0: 500 mutants of 610 sources: 338 checked and equal to Rust (316 changed, 290 with type errors), 162 skipped for parse errors
type_fuzz5: 500 mutants of 610 sources: 332 checked and equal to Rust (310 changed, 291 with type errors), 168 skipped for parse errors
type_fuzz4: 500 mutants of 610 sources: 327 checked and equal to Rust (310 changed, 280 with type errors), 173 skipped for parse errors
22 compiler files, 14563 lines: checked by the Varde checker with 0 errors, equal to Rust; 36237 expression and pattern types (117.1 s)
4 large bombs: whole check equal to Rust, no trap
the bombs need 4002 frames of the 5000 allowed
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 24 filtered out; finished in 373.83s
timeout 1500 just types-slow  1598.23s user 5.45s system 428% cpu 6:13.93 total
types-slow exit=0
```
```text
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 28 filtered out; finished in 834.29s
timeout 2400 just parser-slow  8218.52s user 25.52s system 825% cpu 16:39.00 total
parser-slow exit=0
```
```text
timeout 1200 just check  1020.75s user 8.20s system 500% cpu 3:25.39 total
check exit=0
```
Den første `just check` stoppet på clippy (`assert!` på en konstant); kontrollen er nå en `const`-sjekk. Alene er `just check` grønn. **V10.4.8 er ferdig.** Neste er V10.4.9: gate og rapport.

## V10.4.9 – gate: rapport, første karaktersetting og rettelser (8. desember 2026)
Oliver la seg og ba meg jobbe videre og gå rett på neste steg uten å spørre.

**Rapporten** `docs/reports/v10.4.md` (utkast i `95cbad1`): hva som ble bygget, akseptansen i §8, tabellen Rust-funksjon → Varde-funksjon (laget maskinelt fra kildene; 22 funksjoner har nytt navn og er ført for hånd), kjente svakheter og avvik fra planen. Første `just ci` på `eec4662` var grønn (28:27).

**Første karaktersetting** (fersk underagent som kjørte `just check`, selvsjekken, fuzzdel 3 og bombene selv, og satte inn fire bevisste feil): 4.0 5, 4.1 5, 4.2 6, 4.3 5, 4.4 5, 4.5 5, 4.6 4, 4.7 5, 4.8 4, 4.9 4. Ingenting under 4, men funnene er rettet (`cfd65a8`):
- **Dekningssjekken for `match` var ikke testet ut over dybde 2.** Sensoren satte grensen i `witness` til 2, og ingen test fanget det. Nye genererte kilder `exhaust_depth_32` (hullet bevises, E1094) og `exhaust_depth_33` (Rust gir opp, ingen feil), og nye feilfiler `e_match_tuple3_missing` og `e_match_enum_in_tuple_missing`. Grensen satt til 2, 31 og 33 fanges nå.
- **Ingen feilfil for `<` på en Optional:** ny fil `e_type_optional_ordering` (E1066). Den bevisste feilen fanges nå av `..._on_check_err`.
- Minstetallene i korpuset er hevet til dagens tall.
- `near` i `lib.rs` manglet i inventaret: 161 funksjoner, 139 med samme navn.
- Utdaterte tall i planen er merket som tall fra levering; `docs/STUBS.md` sier ikke lenger at typesjekken bare finnes i Rust, og fører kontrakten `split_errors` som V10.5 trenger.

**Fuzzen fant en ekte feil i porten.** Med de nye filene ble fuzzkildene andre, og `just ci` på `cfd65a8` feilet: `checker_differential_fuzz_matches_rust_7` ga `trap: unreachable`. Halvering av frøene ga frø 13914, og mutanten ble kortet ned til
```varde
fn f() -> ukjent {
    1
}
const A = [f()]
fn main() {
    let x = A
}
```
Konstanten får typen `[T]` der `T` er en uløst variabel i konstantens egen kropp. Når `main` bruker den, slo Varde-`resolve` opp variabelen i `main` sin variabeltabell med indeks, utenfor tabellen. Rust bruker `self.vars.get(v)` og lar en slik variabel stå. Porten gjør nå det samme. Ny feilfil `e_type_const_from_unknown_return` (E1033, bekreftet av Rust); å sette tilbake den gamle indekseringen gir trap i `varde_checker_matches_rust_on_check_err`. De andre stedene der Rust bruker `.get(i)` i sjekken, er alt vernet i Varde (`items.get(i)` og `f.params.get(i)`). Minstetallet for feilfiler er hevet til 297.

**Bevis etter rettelsene** (`7964a96`):
```text
157 sources checked twice (forward, then in reverse) in one program: every dump equal to Rust's
type_fuzz7: 500 mutants of 614 sources: 321 checked and equal to Rust (293 changed, 281 with type errors), 179 skipped for parse errors
22 compiler files, 14568 lines: checked by the Varde checker with 0 errors, equal to Rust; 36243 expression and pattern types (117.1 s)
bench: worst kernel is 1.34x Rust, goal 2x
timeout 4800 just ci  11083.08s user 42.65s system 652% cpu 28:25.19 total
ci exit=0
```
**Andre karaktersetting** (ny fersk underagent på `bbe8b2b`; kjørte `just check`, de store testene og fem egne bevisste feil): 4.0 5, 4.1 5, 4.2 5, 4.3 5, 4.4 5, 4.5 5, 4.6 4, 4.7 5, 4.8 4, 4.9 4. Ingenting under 4, men tre av fem feil slapp gjennom:
- B2: `UInt16`-grensen i `literal_fits` flyttet fra 65535 til 65536;
- B3: armen for tupler i `self_containing` fjernet (`struct S { var t: (Int, S) }` godtas);
- B4: verditypen i en ordbok hoppet over i `sendable` (`melding m(d: [String: K])` med klassen `K` godtas).

Ingen fil i korpuset brukte grensene for `Int16`, `Int32`, `UInt16` eller `UInt32`, og fuzzen kunne verken lage grenseverdier eller endre typer. Sensoren påpekte også at `STATE.md` og planen ikke var oppdatert for 4.9, og at rapporten hadde gamle tall og en død henvisning.

**Rettelser:**
- Sju nye feilfiler, bekreftet av Rust før de ble skrevet: `e_type_self_containing_tuple` (E1118), `e_svc_send_dict_of_class` (E1020) og `e_type_int16_too_big`, `e_type_int16_too_small`, `e_type_int32_too_big`, `e_type_uint16_too_big`, `e_type_uint32_too_big` (E1122). 304 feilfiler i alt, 98 nye i V10.4.
- Ny generert kilde `literal_bounds`: laveste og høyeste verdi for alle åtte heltallstyper, ingen feil. 15 syntetiske kilder.
- Fuzzen (`compiler/fuzz.varde`) har nå grenseverdier (127/128, 255/256, 32767/32768, 65535/65536, 2^31, 2^32, 2^63 − 1, 2^64 − 1 …) og bytter et innebygd typenavn mot et annet. Parserens endringer er nå 1/9 (D121).
- Minstetallene i planens §5 er hevet til det testen krever (304 og 15). `STATE.md`, `ROADMAP.md`, planen og rapporten er oppdatert.

**De tre feilene satt inn på nytt, én om gangen** (raske `types_varde`, fila tilbakestilt etter hver):
```text
CAUGHT B2 UInt16 max 65536  failing: varde_checker_matches_rust_on_check_err
CAUGHT B3 self_containing skips tuples  failing: varde_checker_matches_rust_on_check_err
CAUGHT B4 sendable skips dictionary values  failing: varde_checker_matches_rust_on_check_err
```

**Fuzzen med de nye endringene** fant ingen avvik: 2 633 mutanter sjekket, alle like Rust (`types_varde --include-ignored`: `36 passed; 0 failed`, 445,9 s).

**Gaten:**
```text
304 sources (tests/check/err): whole check equal to Rust; 373 errors with 130 codes
22 compiler files, 14604 lines: checked by the Varde checker with 0 errors, equal to Rust; 36351 expression and pattern types (118.5 s)
bench: worst kernel is 1.32x Rust, goal 2x
just ci  11149.51s user 42.87s system 652% cpu 28:35.43 total
exit=0
```
`just check` alene: 588 grønne, 0 feilet, 94 ignorert (3 min 26 s). `cargo test --workspace -- --list`: 682 tester, 94 ignorert; ingen fjernet.

**V10.4 er ferdig.** Rapporten med karakterer er `docs/reports/v10.4.md`. Neste er V10.5 (IR og backend i Varde); planen `docs/milestones/v10.5.md` er skrevet som revisjon 1, og første oppgave er V10.5.0 (grunnlinje, inventar og prober).

## V10.5 – plan (8. desember 2026)
Planen `docs/milestones/v10.5.md` (revisjon 1) er skrevet før noe kode, som AGENTS.md §3 krever. Undersøkelsen:
- Rust-backenden i V10.5 er ca. 12 100 linjer: `ir.rs` 606, `builder.rs` 203, `lower.rs` 7 222, `rt.rs` 2 471, `opt.rs` 688, `lower_compiler.rs` 319 og `varde-wasmgen` 429. Async, tjenester, UI og meldingsformatet (ca. 4 150 linjer) er V10.6.
- `tests/run` bruker protokoller (3 filer), `comptime` (1) og `weak` (4), så de hører til kjernen i V10.5.
- Optimaliseringen folder flyttall (`+ − × ÷`, heltall til flyttall), og WASM lagrer `f64.const` som IEEE-byte. Varde kan ikke lese bitene i en `Float` i dag; valget tas i 5.0.
- Laveringen bruker `HashMap` for instanser, strenger og hjelpefunksjoner. Om rekkefølgen påvirker utdata, må kartlegges i 5.0.

Sammenligningen har tre nivåer: IR-dump (med og uten optimalisering), WASM-byte og kjøring med riktig utdata og `varde_live == 0`. Neste er V10.5.0.

## V10.5.0 – grunnlinje, inventar og prober (12. desember 2026)
Oliver ba meg fortsette. Arbeidet følger planen `docs/milestones/v10.5.md` §7, 5.0.

**Inventar.** 297 `fn`-deklarasjoner i V10.5-filene i Rust (`ir.rs` 28, `builder.rs` 32, `lower.rs` 164, `rt.rs` 43, `opt.rs` 18, `lower_compiler.rs` 2, `varde-wasmgen` 10), uten testmodulene. De står i planens §2.1.1.

**Grensen mot V10.6** (D125). Jeg satte en midlertidig teller i hver funksjon i `lower_async.rs`, `lower_service.rs`, `lower_ui.rs`, `lower_wire.rs` og `lower_compiler.rs`, kompilerte alle 295 kilder (49 `tests/run`, 22 eksempler, 114 `tests/check/ok`, 110 `tests/parse/ok`) og så hvilke funksjoner som kjørte. Telleren og testen som kjørte den er fjernet igjen; `git status` viste bare de nye filene. Resultat:
- Alle 49 `tests/run` og 15 av 22 eksempler bruker bare syv V10.6-funksjoner (`pick_target`, `is_async_fn`, `awaits_in_block`, `awaits_in_expr`, `cond_tests_rewind`, `rewind_guard_start`, `rewind_guard_end`), og i en funksjon uten `async` gjør de ingenting.
- Eksemplene `01`, `13`, `16` og `17` er enheter (V10.6). `14` gir E0203, `15` gir E0295 og `18` gir E1023, også i Rust.
- 102 av 114 filer i `tests/check/ok` har ingen `main`, og 104 av 110 i `tests/parse/ok` gir en feil.

**Hashrekkefølge** (D124). Alle bruk av `HashMap` og `HashSet` i `lower.rs` og `opt.rs` ble lest. Der noe gås gjennom, sorteres det først (`instances`-nøkkelen, `dispatch`, `conform_fns`, de fangede navnene i en closure og intervallene i `coalesce_locals`). Ingen utdata hviler på hashrekkefølge.

**Prober** (`cargo test -p varde-cli --test stage0_v10_5 -- --nocapture`, 7 tester):
```text
ir_builder: 4739 instructions per unit at 1000, 4756 at 20000 (ratio 1.00)
byte_output: 380 instructions per unit at 10000, 344 at 1000000 (ratio 0.91)
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.96s
```
Forventet utdata for `int_bits` og `float_bits` er regnet ut av Python (`struct` for bitene i flyttall), ikke av stage0. Første forsøk på `int_bits` ga `E1122` på `UInt64(18446744073709551615)`; en type på `let` (`let x: UInt64 = ...`) virker. Det viste seg at feilen kommer to ganger fra Rust-sjekken, fordi `conversion` og `argument` begge sjekker argumentet (lik i Varde-sjekken, D112). Ført i `docs/STUBS.md`, ikke rettet.

**Bevisst feil.** Subnormal-skiftet i `float_bits` (`1 - biased` → `2 - biased`) ble fanget av `stage0_float_bits`, og fila ble tilbakestilt.

**Beslutninger:** D122 (flyttall som byte), D123 (IR som rekursiv enum), D124 (hashrekkefølge), D125 (grensen mot V10.6), D126 (IR-dumpen leses av Varde i koderens tester).

**Hendelse.** Første `just check` etter endringene ble stoppet av signal 14 etter 5:26: maskinen hadde lastgjennomsnitt rundt 43 fra annet arbeid, og `cargo test` nådde 300-sekundersgrensen. Ingen av prosessene var mine. En andre kjøring havnet også over grensen (5:01), og `ps` viste en fremmed prosess (`copilot`) på ca. 800 % CPU, som jeg lot stå. Trinnene i `just check` (fmt, clippy uten advarsler, `varde fmt --check`, `cargo test --workspace`) ble så kjørt for hånd med 1 200 s som tidsgrense i stedet for 300 s; justfilen er ikke endret:
```text
passed 595; failed 0; ignored 94 (588 + de 7 nye probene)
perl -e 'alarm shift; exec @ARGV or die' 1200 cargo test --workspace -q  1237.72s user 13.33s system 474% cpu 4:23.64 total
```
Ingen test er fjernet eller svekket. **V10.5.0 er ferdig.** Neste er V10.5.1.

## V10.5.1 – IR, dump og WASM-koding (12. desember 2026)
Arbeidet følger planen `docs/milestones/v10.5.md` §7, 5.1.

**Bygget.** `compiler/ir_ops.varde` (generert fra Rust-kildene: `Op` med 76 caser, indeks, opkode og navn), `compiler/ir.varde` (IR-typene, FNV-fingeravtrykket, `seal_table`, `code_fingerprint`, `closure_table_bytes`), `compiler/ir_dump.varde` (dumpen og leseren `ir_reader`) og `compiler/wasm.varde` (koderen). Rust-siden er `tests/support/ir_dump.rs` og `crates/varde-cli/tests/ir_varde.rs`. Navnene `IrFunc`, `IrImport`, `IrGlobal`, `IrModule` og at `FuncBuilder` kommer i 5.3 står i D127.

**Stage0-funn underveis** (ingen rettelse nødvendig, alle omgått i Varde-koden): `hex_digit` finnes allerede i `lexer.varde` (alle filer i `compiler/` deler navnerom), `extend` kan ikke brukes som metodenavn.

**Resultat** (`cargo test -p varde-cli --test ir_varde -- --include-ignored`):
```text
corpus modules: 98 from tests/run, 38 from examples
ir_sample0/1: 1180/1165 lines of Varde, ran in 4.12/4.80 s
ir_enc0..7: 3790 lines of Varde, ran in about 12.7 s each
ir_corpus0..7: 280 lines of Varde, ran in 8.8-13.4 s
test result: ok. 6 passed; 0 failed; 0 ignored
```

**Bevisst feil.** 17 plantede feil (wasm 8, ops 2, fingeravtrykk/lukketabell 4, dump 2, leser 1) ble satt inn én og én mot `varde_ir_matches_rust_sample`; alle ble fanget, og alle filer er tilbakestilt (`git status` viser bare nye filer).

**Hele testsuiten** (fmt, clippy uten advarsler, `varde fmt --check`, `cargo test --workspace`): `passed 599; failed 0; ignored 96` (595 + 4 nye, og 2 nye ignorerte som `just ir-slow` kjører). Testen `varde_leb128_matches_rust` kom til etter denne kjøringen og er kjørt for seg (1 passed). Ingen test er fjernet eller svekket. **V10.5.1 er ferdig.** Neste er V10.5.2.

## V10.5.2 – runtime-hjelperne (12. desember 2026)
Arbeidet følger planen `docs/milestones/v10.5.md` §7, 5.2.

**Bygget.** `compiler/builder.varde` (`FuncBuilder` med lukninger som fanger byggeren, D128) og `compiler/rt.varde` (alle 37 funksjonene i `varde-ir/src/rt.rs`, `rt_new` og `finish`). Et skript oversatte de rette kallene i `rt.rs` (`b.get(x);` til `b.get(x)`, `Op::I32Add` til `Op.i32Add`, lukkesyntaks, flyttallskonstanter til heksbiter) og resten ble rettet for hånd mot kompilatoren: lukninger som tar lukninger i `float_to_str` og `str_split`, `for (a, b) in [...]`, `Option` i `str_concat`, og `weak` som er et nøkkelord. Resultatet ble formatert med `varde fmt`.

**Funn i stage0** (ingen rettelse nødvendig): en klasse kan ikke ha `const` inni seg; `weak` kan ikke brukes som navn på en lokal; en lukning uten kontekst trenger en typeannotering (`let shift: (Int, Int, Int, Int) -> Void = ...`).

**Resultat** (`cargo test -p varde-cli --test rt_varde -- --nocapture`):
```text
runtime: 37 functions, 2584 lines of output, 5312 bytes of WASM lines
rt_matches: 27 lines of Varde, compiled in 0.33 s, ran in 0.10 s
test result: ok. 1 passed; 0 failed; 0 ignored
```

**Bevisst feil.** 17 plantede feil (5 i byggeren, 12 i hjelperne) ble satt inn én og én; alle ble fanget, og begge filene er tilbakestilt.

**Hele testsuiten** (fmt, clippy uten advarsler, `varde fmt --check`, `cargo test --workspace`): `passed 601; failed 0; ignored 96`. `just types-slow` (Varde-sjekken mot Rust på hele `compiler/`, nå 28 filer): `12 passed; 0 failed` på 387 s. Ingen test er fjernet eller svekket. **V10.5.2 er ferdig.** Neste er V10.5.3.

## V10.5.3 – lavering 1: verdier og kontrollflyt (12. desember 2026)
Arbeidet følger planen `docs/milestones/v10.5.md` §7, 5.3 og D129.

**Bygget.** `compiler/lower.varde` (typer, `Repr`, `Fx`, `Lowerer`, hjelpere som `has_try` og `captured_names`), `lower_fn.varde` (funksjoner, skop, setninger), `lower_expr.varde` (uttrykk, tekst, enkle operatorer), `lower_call.varde` (binære operatorer, `if`, kall, `foreign`, `member`), `lower_builtin.varde` (innebygde funksjoner, tilordning, `for`), `lower_unit.varde` (inngang, `pick_target`), `lower_stubs.varde` (det som kommer i 5.4/5.5/V10.6) og `float_bits.varde`. `FuncBuilder` fikk `f64v(Float)` og `f64_bits(UInt64)`.

**Funn i stage0** (ingen rettelse nødvendig): `throws` er et nøkkelord og kan ikke være navn på en lokal; en `match`-arm med tilordning trenger blokk (`=> { x = 1 }`); `return` kan ikke stå som uttrykk i en arm; `varde` har ingen tegnliteral, så `Char` kommer bare fra `for c in "tekst"`. Navnene `contains_int` og `hex_digit` fantes fra før (felles navnerom).

**Resultat** (`cargo test -p varde-cli --test lower_varde`):
```text
varde_lowering_matches_rust_core ... ok (24 av 24 sammenlignet)
varde_lowering_matches_rust_sample_of_run ... ok (compared 14 of 49)
varde_lowering_matches_rust_generated ... ok (minst 140 av 240 sammenlignet)
```
Første kjøring av `core` ga 22 av 24 like; de to siste manglet `foreign` (parameterstandard) og `member` (egenskap uten parenteser) og var begge `unported`. Etter at de var porten var alle 24 like. Første kjøring mot `tests/run` fant en ekte forskjell: Varde ga E0294 for navnet på en type (`felter(Punkt)`) der Rust lavererer; stubben `type_value` svarer nå `unported`, og stubbene `slot` og `member_const` likeså, slik at en manglende port aldri ser ut som en Rust-feil.

**Bevisst feil.** 20 plantede feil satt inn én og én; 17 fanget (differanse i IR-dumpen), 3 uten forskjell fordi koden de endrer ikke nås ennå (se milepælsplanen). Alle filer er tilbakestilt.

**Hele testsuiten** (fmt, clippy uten advarsler, `cargo test --workspace`): `passed 604; failed 0; ignored 96` (601 + 3 nye). `just types-slow` er kjørt etter at filene kom til i `compiler/` (se under). Ingen test er fjernet eller svekket. **V10.5.3 er ferdig.** Neste er V10.5.4.


## V10.5.4 – lavering 2: data (12. desember 2026)
Arbeidet følger planen `docs/milestones/v10.5.md` §7, 5.4 og D129.

**Bygget.** `compiler/lower_data.varde` (felter, `type_fns`, konstruksjon med standardverdier, enum-verdier, mønstertest og binding, `if let`/`guard let`, `match`), `lower_place.varde` (steder for tilordning, `unique`/`take`/`put`, tilordning, kall av muterende metoder) og `lower_text.varde` (`text_fn`, `eq_fn`, `cmp_fn`). `compare` bruker nå `eq_fn`/`cmp_fn` for structs, tupler og enums med data. Stubbene i `lower_stubs.varde` for dette er fjernet.

**Funn i stage0.** Stage0 godtar to metoder med samme navn i `extend Lowerer` i ulike filer, og den siste vinner i det stille. En gammel stubb skjulte slik en portet funksjon (`bind`, `propagate`). Ny test `lowerer_methods_are_defined_once` feiler nå hvis et navn er definert to ganger. `class` er et nøkkelord og kan ikke være navn på en lokal.

**Resultat** (`cargo test -p varde-cli --test lower_varde`):
```text
varde_lowering_matches_rust_core ... ok (24 av 24)
varde_lowering_matches_rust_data ... ok (17 av 17 sammenlignet)
varde_lowering_matches_rust_sample_of_run ... ok (compared 20 of 49; resten unported: lister, ordbøker, closures, do, protokoller)
varde_lowering_matches_rust_generated ... ok
lowerer_methods_are_defined_once ... ok
```
Dataprogrammene var like Rust på første kjøring etter at testkildene besto typesjekken (de måtte rettes for syntaks: enum-caser uten `case`, `mut fn`, `Equatable`/`Comparable`).

**Bevisst feil.** 15 plantede feil satt inn én og én. 11 ble fanget med en gang. Tre slapp gjennom (`.none` som 1, vakt uten `unbind`, feltforskyvning i case) og ble fanget etter at to nye programmer kom til (`match_guard_strings`, `optional_cases`) og et mønster i mutasjonsskriptet ble rettet. Én er en ekvivalent endring (`weak`-felt er `Repr.ptr` uansett). Alle filer er tilbakestilt.

**Hele testsuiten** (fmt, clippy uten advarsler, `cargo test --workspace`): `passed 606; failed 0; ignored 96`. `just types-slow`: `12 passed; 0 failed` på 534 s. Ingen test er fjernet eller svekket. **V10.5.4 er ferdig.** Neste er V10.5.5.


## V10.5.5 – lavering 3: resten av kjernen (13. desember 2026)
Arbeidet følger `docs/milestones/v10.5.md` §7, 5.5, D115 og D129.

**Bygget.** `compiler/lower_array.varde` (lister og ordbøker, skriving til elementer, samlingsmetodene), `lower_closure.varde`, `lower_proto.varde` (protokollverdier, dispatchere, `is`, `as?`), `lower_error.varde` (`do`/`catch`). `builtin` og `fn_call` er skrevet om for protokollkall og tidlige argumenter. Async, meldingskall og vertsfunksjoner gir fortsatt `unported` (V10.6).

**Resultat** (`cargo test -p varde-cli --test lower_varde`):
```text
varde_lowering_matches_rust_on_run ... ok (49 av 49 sammenlignet, ingen hoppet over)
varde_lowering_matches_rust_collections ... ok (10 av 10)
varde_lowering_matches_rust_not_yet ... ok (3 av 3, E0294 likt med Rust)
varde_lowering_matches_rust_generated ... ok (156 sammenlignet)
```

**Bevisst feil.** 25 plantede feil, én og én, alle fanget (første forskjell i IR-dumpen). Først slapp to gjennom, E23 (`continue`-dybde i `for` over liste) og E24 (`try`-midlertidige i tekst); de er de to fra 5.3 som ventet på lister. To nye programmer (`continue_in_owned_for`, `text_with_try_second_part`) fanget dem. Alle filer er tilbakestilt.

**Funn: minnet.** `just types-slow` feilet i `varde_checker_checks_the_compiler_itself` med «trap: unreachable» da `compiler/` ble 27 503 linjer (25 347 ved 5.4). Kallstakken ved fellen (hentet fra `call_stack` i motoren, midlertidig utskrift som er fjernet) viste `rt_alloc` ← `rt_arr_reserve` ← `SpanTable.flush`, og minnet sto på 65 536 sider (4 GiB). Runtimen har frilister bare opp til 512 byte (`SMALL`), så store blokker som bygges på nytt, blir døde. `flush` slår nå sammen på stedet fra baksiden (D130). Selvsjekken tar 116 s alene; alle 12 `types-slow`-tester er grønne (343 s). Samme feil kan komme tilbake når kompilatoren kjører som WASM i V10.7; da får runtimen størrelsesklasser (se `docs/STUBS.md`).

**Hele testsuiten** (fmt, clippy uten advarsler, `cargo test --workspace`): `passed 608; failed 0; ignored 96`. Ingen test er fjernet eller svekket. **V10.5.5 er ferdig.** Neste er V10.5.6.



## V10.5.6 – optimalisering (13. desember 2026)
Arbeidet følger `docs/milestones/v10.5.md` §7, 5.6 og D122.

**Bygget.** `compiler/opt.varde`: en port av `crates/varde-ir/src/opt.rs` (688 linjer Rust). Folding i `fold`/`push`/`reduce`/`binary`, inlining i `inline_calls`, `remove_unreachable` og `coalesce_locals` med samme rekkefølge på passene som Rust. Heltall regnes med `omsluttPluss`/`omsluttGange` og `UInt64` for usignert regning; `i32` holdes som fortegnsutvidet `Int` og bringes tilbake med `wrap32`. Flyttall går gjennom `float_to_bits`/`float_from_bits`. `lower_unit` kaller `optimize_module` før `seal_table`.

**Resultat:**
```text
varde_optimizer_matches_rust ... ok (147 av 147 sammenlignet: IR-dump og WASM-byte)
varde_optimizer_matches_rust_on_modules ... ok (1 203 moduler)
varde_optimizer_matches_rust_on_modules_sample ... ok
optimizer_modules_exercise_the_rewrites ... ok
```
Første kjøring var lik Rust på alt, også flyttall.

**Bevisst feil.** 34 plantede feil, én og én. 21 ble fanget av korpustesten. 13 slapp gjennom: korpuset når ikke de omskrivingene (skift og usignerte sammenligninger av to konstanter står bak en sjekk i den lavererte koden, og overflyt i konstant `+` og `-` kommer ikke fra programmene). Derfor ble modultesten (`opt_varde.rs`) laget, og den fanget alle 13. En av dem (`<` i stedet for `<=` ved deling av plass) slapp først gjennom også der, fordi `LocalGet`+`Drop` foldes bort før deling av plass regnes; en egen modul (`loop_end_touch`) fanget den. Alle filer er tilbakestilt.

**Hele testsuiten** (fmt, clippy uten advarsler, `cargo test --workspace`): `passed 612; failed 0; ignored 96`. `just types-slow`: `12 passed; 0 failed` på 353 s. Ingen test er fjernet eller svekket. **V10.5.6 er ferdig.** Neste er V10.5.7.


## V10.5.7 – hele kjeden og `kompilator`-ABI-en (13. desember 2026)
Arbeidet følger `docs/milestones/v10.5.md` §7, 5.7 og D131.

**Bygget.** `compiler/backend.varde` kobler parser, typesjekk, lavering, optimalisering og koding i `compile_source` (Rusts `varde_cli::compile`). `Kompileringsresultat` har `ok([UInt8])` og `feil(String)`; feilen er én linje per feil, `linje:kolonne: error[KODE]: melding`. Enheten `VardeKompilator` ligger i `selfhost/unit.varde` (fire linjer), og standardbiblioteket er tekst i `compiler/std_source.varde`, skrevet av testen `std_source_is_in_sync` (D131).

**Resultat** (`cargo test -p varde-cli --test backend_varde`, x86-64):
```text
std_source_is_in_sync ... ok
varde_compiler_runs_the_run_corpus ... ok (49 av 49: samme byte som Rust, riktig utdata, varde_live == 0)
varde_compiler_reports_not_yet ... ok (604 avviste kilder: samme linje, kolonne, kode og melding som Rust)
varde_compiler_builds_hello ... ok (V10.1b-gaten gjennom V9-ABI-en med varde-host-mock; negativ kilde gir status 1, ugyldig inndata status 2)
test result: ok. 4 passed; 0 failed ... finished in 67.88s
```

**Funn: NaN er avhengig av maskinen (D132).** Første `cargo test --workspace` på x86-64 (skyen; til nå har alt kjørt på ARM-Mac) feilet i `varde_optimizer_matches_rust_on_modules`: Rust-folderen ga `0xfff8…` for `0.0 / 0.0` (x86 setter fortegnsbiten), Varde ga `0x7ff8…`. Rettet i Rust (`canonical_nan` i `opt.rs`, enhetstest `folded_nan_is_the_canonical_quiet_nan`) slik at bytene ikke avhenger av byggemaskinen. Ingen test er svekket.

**Bevisst feil.** I forrige økt ble 9 feil plantet i den nye koden og 8 fanget; den siste ble vurdert som en ekvivalent endring (notatet i STATE ved `f44bc58`). Jeg har ikke plantet nye feil i denne økten. NaN-feilen over er fanget av `varde_optimizer_matches_rust_on_modules` på en annen arkitektur enn den var skrevet på.

**Hele testsuiten** (fmt, clippy uten advarsler, `cargo test --workspace --no-fail-fast`, x86-64): `passed 597; failed 0; ignored 88` (ARM-Mac teller 612 / 96, fordi `varde-aot/tests/jit.rs::arm64` bare kompileres på aarch64). `types-slow`: `12 passed; 0 failed` på 645 s (x86-skyen er tregere enn Mac), selvsjekken traff ikke minnegrensen. **V10.5.7 er ferdig.** Neste er V10.5.8.


## V10.5.8 – full differensial, fuzz og robusthet (14. desember 2026)
Arbeidet følger `docs/milestones/v10.5.md` §7, 5.8 og D133. Testene står i `crates/varde-cli/tests/backend_full_varde.rs`; hjelperne som `backend_varde.rs` delte, ligger nå i `tests/support/backend_driver.rs`. Store tester er `#[ignore]` og kjøres av `just backend-slow` (én om gangen); et utvalg av hver går i `just check`.

**Resultat** (`just backend-slow`, x86-64, ca. 80 min til sammen):
```text
varde_backend_matches_rust_on_corpus_programs ... ok (72 kilder: 64 moduler og 3 avvisninger like Rust; 5 venter på V10.6)
varde_backend_matches_rust_on_corpus_parse    ... ok (409 kilder: 403 avvisninger like; 6 venter på V10.6)
varde_backend_matches_rust_on_corpus_check    ... ok (418 kilder: 2 moduler og 406 avvisninger like; 10 venter på V10.6)
varde_backend_matches_rust_on_corpus_rest     ... ok (spesifikasjonen, std, compiler/, stage0-prober, 12 grensekilder, 4 feilantall og 150 genererte)
varde_backend_compiles_the_compiler_itself    ... ok (28 616 linjer, 228 s, samme modul som Rust byte for byte)
backend_is_deterministic                      ... ok (16 kilder i begge rekkefølger og en tredje runde)
backend_differential_fuzz_matches_rust_0..3   ... ok (11 773 mutanter, 1 323 kompilert til moduler, 10 450 avvist, alle like Rust)
backend_survives_bombs                        ... ok (10 000 funksjoner, lokale og caser, 10 000 feil, største nøsting og én til, 990 ledd, 80 000 byte tekst)
backend_stack_use_is_within_budget            ... ok (4 996 rammer brukt av hjelperen; kontrollkjøring med 50 igjen feller)
backend_stack_need_is_measured                ... ok (kompilatoren trenger 2 982 av 5 000 rammer)
```

**Funn.**
- Kompilatoren kompilerer seg selv uten å nå minnegrensen, og modulen er lik Rusts. Det er stage1 mot stage2 for V10.7.
- Minnegrensen (D130) kom tilbake i fuzzen: 3 500 mutanter i ett program fylte 4 GiB. Generatoren tar 400 frø om gangen (D133).
- 11 tester samtidig ble drept for minnet i skyen; `just backend-slow` går med `--test-threads 1`.
- 5 programmer, 10 sjekkfiler, 6 parsefiler og 3 spesifikasjonsblokker bruker V10.6 og er ført som «venter» (D133).

**Bevisst feil.** 11 plantede feil i `compiler/`, én og én, alle fanget til slutt: kolonne +1, ingen optimalisering, grensen på 50 feil satt til 51, kolonne telt i byte, avmaskert LEB128, `UInt16` ikke avkortet, feil spenn for lavereringsfeil, feil skille mellom feillinjer, `Int16` utvidet fra 8 bit, kant i `wrap32` og feil maske for usignerte tall. To slapp først gjennom alle nivåer og ga nye kilder: grensen på 50 feil (bomben med 10 000 feil viser bare de 50 første, så nå finnes kilder med 49, 50, 51 og 52 feil) og `UInt16` (`every_width` har nå `~`, `<<` og `>>`). Fire feil fanges bare av de store testene (blant dem LEB128 og modulen for hele kompilatoren), så de store testene gjør nytte. Alle filer er tilbakestilt.

**Hele testsuiten** (fmt, clippy uten advarsler) kjøres i 5.9. Ingen test er fjernet eller svekket. **V10.5.8 er ferdig.** Neste er V10.5.9.


## V10.5.9 – gate og rapport (13. desember 2026)

**Gate.** `VARDE_TIME_SCALE=4 just ci` på x86-64 Linux (skyen, 4 kjerner) er grønn; det filtrerte utdraget står i `docs/reports/v10.5-ci-utdata.txt`. `backend-slow` tok 4 469 s (13 bestått), `types-slow` 649 s (12), `parser-slow` 2 015 s (28).

**Funn i gaten.**
- Tidsgrensene i `justfile` er målt på Mac og er for stramme i skyen. Løst med `VARDE_TIME_SCALE` (D134).
- `fuzz_smoke` (`parser_never_panics`, iterasjon 142 467) fant en ekte feil i Rust-optimereren: `-do { return 5 }` ga en ugyldig modul med optimalisering på. Siste `return` ble fjernet etter folding, og folding kan trekke en `return` med operander under ut av en blokk. Rettet ved å fjerne den før folding, likt i `opt.rs` og `opt.varde` (D135). Regresjonstest plantet og fanget.
- Den uavhengige gjennomgangen (fersk underagent) ga 5.9 karakter 3 på førsteutkastet og fant: tre feil rader i funksjonstabellen (navnet ble slått opp i alle filer), `compiler_entry`/`compiler_abi` som ikke er portert (D136), pending-listen som bare var `>=`-grenser og ordsjekken som ga treff inni andre ord, at dokumentene ikke var synkronisert, og at `just ci`-utdata manglet. Alt er rettet eller ført som kjent svakhet.

**Endringer.** Pending-listen er festet (`PENDING_V10_6`, 24 navn, likhetssjekk i `compare`, heltordsjekk, og en rask test som sjekker at hvert navn er en ekte kilde som Rust kompilerer). Tabellen er laget på nytt per fil.

Ingen test er fjernet eller svekket. **Neste er V10.6.**


## V10.6 – hele språket i Varde-backenden (13. desember 2026)

Arbeidet følger `docs/milestones/v10.6.md`. Rekkefølgen ble en annen enn planlagt: async og verten først (6.1 og 6.5 hører sammen, siden verts-oppgavene er async), så meldingsformatet og tjenestene, så apper, og til slutt kompilatorenheten. Fem nye filer i `compiler/` (`lower_async`, `lower_ui`, `lower_wire`, `lower_service`, `lower_compiler`, 4 587 linjer), og krokene i de eldre lavereringsfilene ble gjort ekte.

**Resultat.** `VARDE_TIME_SCALE=4 just ci` grønn på x86-64 (3 t 14 min, 118 «ok», 721 bestått, 0 feilet; utdrag i `docs/reports/v10.6-ci-utdata.txt`). `PENDING_V10_6` er tom, og `MAX_PENDING` er fjernet. 88 enhetssaker er like Rust (49 moduler, 39 avvisninger), enhetsfuzz 12 259 mutanter like, uoptimert IR for 64 enhetskilder lik, modulene fra Varde kjører i scenarioene fra `ui.rs` og `services.rs`, og Varde lavrer `VardeKompilator` selv (431 s) til samme enhet som Rust.

**Funn.**
- Hoisting av `await` krevde ikke syntetiske setninger, bare en `mode` per setning og tre felt på `Lowerer` (D137).
- 15 plantede feil: 12 fanget med en gang, 2 slapp gjennom (array i en melding, `await` i en betingelse) og ga to nye kilder, 1 måtte kjøres for seg. Alle er fanget.
- Pakken har vokst til 33 542 linjer, og da falt både «hello»-porten og selvkompileringstesten med «out of bounds memory access»: runtimen gjenbrukte ikke store blokker, og en adresse som gikk rundt nær 4 GiB ga skriving utenfor minnet. Rettet i Rust og Varde likt med størrelsesklasser (D139).
- `backend-slow` kjørte ikke «hello»-porten for den lavrerte enheten; den ble lagt til i `justfile`.

Ingen test er fjernet eller svekket. Terskelen for enhetsfuzzen ble ikke senket etter en feil; den ble delt i fire deler med en samlet grense.

## 2026-12-13 – V10.7 Selvkompilering
**Gjort.**
- V10.7.0 (måling): stage1 bygget av Rust på 1,8 s (964 170 byte); stage1 på «hello» 1 s (81 sider, 5 MiB, `live` 2); stage1 på pakken (33 549 linjer, 1 121 321 byte) 423 s, 2 859 sider (178 MiB), og resultatet er lik stage1. Enheten velges uten navn, så ABI-en er uendret (D140).
- V10.7.1: `Harness::run(Stage1..3)`, `bootstrap()`, `for_repo`, `varde bootstrap`, `just bootstrap` og `the_bootstrap_chain`. Første lokale kjøring: 885 s (stage2 440 s, stage3 443 s), alle tre 964 170 byte.
- V10.7.2: `CompilerUnit` og korpuset på stage3. Første kjøring: «stage3: 68 modules and 602 rejections equal to Rust»; etter at `tests/units` kom med: 80 moduler og 630 avvisninger.
- V10.7.3 (ren kopi): `git clone` av grenen til `/tmp/clean`, `just bootstrap`: bestått på 1 083,7 s, alle stadier 964 170 byte, 80 moduler og 630 avvisninger. Kopien ble slettet.
- V10.7.4: `VARDE_TIME_SCALE=4 just ci`, 15:14–18:57 UTC: 122 «test result: ok», 725 bestått, 0 feilet. `bootstrap` i CI-en: stage1 2 s, stage2 456 s, stage3 439 s, 2 859 sider, 80 moduler og 630 avvisninger, 1 095,6 s.

**Plantede feil (utdata fra kjøringene).**
- `SMALL = 520` i `compiler/rt.varde`: stage2 og stage3 ble like (964 170 byte hver), men testen feilet med «the module Varde makes is not the one Rust makes» (stage1 ≠ stage2). Derfor kreves begge likhetene (D140).
- `i32(k+1)` i første av tre tilstandsnummer for `await` i `compiler/lower_async.varde`: kjeden bestod (alle stadier 964 174 byte), korpusfasen feilet med 10 avvik (`examples/13_capabilities`, `async_hoist_01`, `byte_files_01`, `hot_reload_05`, `leaks_01`, `ui_02`–`ui_06`).
- Revisoren (fersk agent) plantet to egne: kolonneregning i `source_map.varde` (byte i stedet for tegn): kjeden bestod, korpusfasen feilet (4 diagnostikker feil, f.eks. `e_unicode_space_then_error.varde` 6:13 mot 6:17); og motsatt rekkefølge i `lower_closure.varde` `sorted_names`: stage1 (964 170) ≠ stage2/3 (963 828), `stage2 == stage3` holdt.

**Funn.**
- Overvåkingen min slo alarm på ordet «panicked» fra `checker_stack_need_is_measured`, som med vilje fanger felle-kall; testen bestod. Sjekk `test result: FAILED`.
- Revisoren (karakter 4, dokumentasjon 3) fant at `varde bootstrap` ga exit 0 selv om stage1 ≠ stage2, at tellelinjen i korpustesten sa «equal to Rust» før feilene var sjekket, at terskelene var løse (300 mot 599/630 målt), at «`varde_live` er 0» ikke var testet slik planen sa, at fartsfeil i `bootstrap()` ikke hadde raske tester, og at journal og flere dokumenter var utdaterte. Alt rettet: `Report::judge` feiler på stage1 ≠ stage2 og sier første avvikende byte, nye raske tester (avvist kilde, for stor kilde, kjeden stopper, tre stadier), `live` sjekkes etter hver kompilering (D141), importene til enheten sjekkes, terskler på målte tall, opprydding av arbeidsmappen, utdaterte dokumenter rettet.

Ingen test er fjernet eller svekket.
**nbody (D146).** `cse` husker lastinger over lagre som ikke kan overlappe (samme basis, ulike byte; alltid) og, for Varde-moduler, over lagre av annen klasse (`lower_x86_64_typed`, bevist med korpustest typet mot vanlig). x86-64 flyttallsaritmetikk er to-adresse og float load/store går direkte til hjemmeregister. nbody 6,7× → 4,1×.

**Registeroverta (D147).** Allokatoren lar resultatet dele register med en døende første operand (liveness per instruksjon, reservert til begge intervallene er slutt). Min første versjon var feil for blokker som ligger etter i oppsettet; korpustesten (`dict_index.varde`) fanget det før commit. Multiplikasjons-overflow bruker OF fra `imul`; `x/2` uten `sar`.

**D148 (dict).** `d[k] ?? x` og `d[k] = v` uten valgfri-boks, og oppdatering av par på stedet når RC = 1; speilet i Varde-kompilatoren. `dict` 8,0 → 2,6 ms (ca. 1,3× mot Rust med overflow-sjekk). To nye kjøretester (`dict_coalesce`, `dict_update`); plantede feil (ignorer RC, glemt nøkkelfrigjøring) fanges. Hele arbeidsområdet (109 testbinærer) og bootstrap ok: stage1 = stage2 = stage3 = 976 373 byte. Gjenstår: nbody, primes, strings, dispatch; ny uavhengig vurdering (mål ≥ 5).


## 2026-12-13 – V10.8 Herding
**Gjort.**
- V10.8.0: utdaterte V10-påstander rettet i STUBS, spec, FOR-TINDR, developing-en/no, STATE, ROADMAP og `docs/milestones/v10.md` (V10.1 og V10.5–V10.7 avkrysset). V10.1 var ferdig hele tiden; bare avkrysningsboksen og statuslinjen var gamle.
- V10.8.1: ren kloning (commit `fd830ab`), `VARDE_TIME_SCALE=4 just ci`: 122 suiter, 729 bestått, 0 feilet, 20:18–23:55 UTC (3 t 37 min). Bootstrap i den kjøringen: stage2 445 s, stage3 447 s, 964 170 byte, 80 moduler og 630 avvisninger, 0 avvik.
- V10.8.2: `just x86-native` 8 bestått. ARM64 er ikke kjørt (skyen er x86-64); kommandoer til Oliver står i `docs/reports/v10.md`.
- V10.8.3: fersk revisor for hele V10: første runde (a5 b5 c5 d3 e4, samlet 4). Planlagt feil i `compiler/wasm.varde` (`sleb`) ble fanget på 4,3 s av to raske tester.

**Funn og rettelser (revisoren).** ROADMAP sa «ikke startet»; planen for V10.8 var uten avkrysninger; STATE hadde utdaterte maskin- og tidsnotater; en påstand om `just bench` var unøyaktig (kompilatorfarten kjører også på x86-64, AOT-mot-Rust gjør ikke det og teller likevel som bestått); utdraget manglet kommandolinjer og x86-native-resultatet; «Hva som ikke er gjort» manglet D141, ARM64-testtall og at taggene `v0`–`v9` ikke finnes på GitHub. Alt rettet.

Ingen test er fjernet eller svekket.

## 2026-12-14 – V11-ytelse: måling og første forbedringer (x86-64)
**Gjort.** Målerigg (`just perf`; `tests/perf_x86.rs`, `tests/perf_varde.rs`, `tests/perf/*.varde`, `support/native_module.rs`): hele Varde-programmer kjørt nativt mot samme algoritme i Rust. Ny optimerer i `varde-aot`: `opt.rs`, `cse.rs`, `rc.rs`, flyttallsregistre og bedre registertildeling (D142). Forholdstall nå: fib 3,1, collatz 1,8, primes 5,5, mandelbrot 1,6, bintrees 1,0, nbody 6,7, spectral 2,9 (første målinger 5,5, 8,2, 11,5, 4,4, 1,3, 45, 7,4).
**Funn.** Allokatoren ga hjem til registernumre ingen definerte og spilte reelle verdier (stor gevinst da det ble rettet). Varde-kompilatoren skriver ut overflow-sjekkene for `Int` for hånd (som sekvenser og som greiner), så de ble kjent igjen og blir `jo`. Retain/release rundt hver feltlesing var den dominerende kostnaden i objektkode. Alt dette ligger i `varde-aot`, så modulene er uendret.
**Feil underveis.** Min første `cse` antok at «tatt gren» betyr verdien 1 (for en betingelse som ikke er en sammenligning), og `every_run_test_matches_the_interpreter_on_x86` falt på `collections.varde` og `while_let_queue.varde`; rettet og dekket av en egen test. Planting av feil i hver ny passe ble fanget (D142). Ingen test er fjernet eller svekket.
**Ikke gjort.** ARM64-måling; mål 1,5× er ikke nådd for primes, nbody og fib (årsaker i rapporten).

**Senere samme natt (P3).** Tre nye programmer (dispatch 1,6×, dict ≈ 650×, strings ≈ 340×). `strings` rettet med `rt_str_append` (D143, likt i Rust og Varde; `rt_varde` krever 38 funksjoner, korpus-vaktene 50 filer; ny `tests/run/string_append.varde`): nå 1,6×, bootstrap stage2 = stage3 (963 858 byte), 0 forskjeller. `dict` ble rettet etterpå med hash-indeks i `WEAK`-ordet (D145, ≈ 650× → 5×; bootstrap stage2 = stage3 igjen, 82 moduler, 0 forskjeller). Forkastet: typet minne i `cse` (nbody −35 %, men usant for vilkårlig WASM) og sjekkeliminering av grenser innen blokk (ingen målbar effekt).

**D148 (dict).** `d[k] ?? x` og `d[k] = v` uten valgfri-boks, og oppdatering av par på stedet når RC = 1; speilet i Varde-kompilatoren. `dict` 8,0 → 2,6 ms (ca. 1,3× mot Rust med overflow-sjekk). To nye kjøretester (`dict_coalesce`, `dict_update`); plantede feil (ignorer RC, glemt nøkkelfrigjøring) fanges. Hele arbeidsområdet (109 testbinærer) og bootstrap ok: stage1 = stage2 = stage3 = 976 373 byte. Gjenstår: nbody, primes, strings, dispatch; ny uavhengig vurdering (mål ≥ 5).

**D149–D151 (nbody, dispatch, primes).** D149: grensesjekker som allerede er passert hoppes over i enkoderen, kortere adresseberegning (nbody 4,0 → 3,1). D150: signert divisjon og rest med konstant blir multiplikasjon med magisk tall (ny intern op `I64_MULH_S`; dispatch 1,6 → 1,1). D151: `[Bool]` bruker 1 byte per element (DROP-ord −2, speilet i alle `compiler/*.varde`-filene som D139-mønsteret krever), og ulest innlasting fjernes bare i typet modus (primes 40 → 23 ms, 5,3× → 2,8×). Ny kjøretest `bool_arrays` (korpus 54 filer; vaktene 53 → 54, ingen assert endret). Plantede feil i hver endring fanges og er rullet tilbake. Hele arbeidsområdet (109 testbinærer), clippy, fmt og bootstrap ok (stage1 = stage2 = stage3 = 977 496 byte, 85 moduler, 0 forskjeller). Feil underveis: en `shift`-variabel i `arr_reserve` før hurtigsti-utgangen gjorde at funksjonen ikke lenger ble innlinjet (40 ms); flyttet rett før `arr_alloc`. Gjenstår: nbody 3,0×, primes 2,8×, fib 2,2×, spectral; ny uavhengig vurdering (mål ≥ 5).

**D152 (maskinkode-fyll).** Fire små x86-64-endringer (last rett i resultatregisteret; register-deling for løkkevariabler og blokkparametere i `regalloc.rs`; hopp over videresendingsblokker; felles grensesjekk for lastinger i rekke), målt i instruksjoner per kjøring fordi tiden på den delte maskinen svinger ±30 %: primes −20 %, collatz −19 %, nbody −10 %, dispatch −9 %. Underveis ga en første versjon av kjedene en feil kjøring i `primes` (løkkevariabelen ble overskrevet av en verdi som var regnet fra en kopi av den); perf-riggens utdatasjekk fanget den, rotsjekken og «operanden er død der resultatet blir født» er lagt til, og en alloc-test dekker tilfellet. Hele arbeidsområdet (109 binærer), clippy, fmt og `just x86-native` ok.

**D153 (revisorens funn, fib).** Revisor runde 2 ga 4/4/3/4/4 (rapport i `perf-baseline.md` §8). Rettet: feil i forhåndssjekken for grenser (første last som skriver adresseregisteret), seks manglende tester med plantede feil, dokumentfeil (fib-tall, utdaterte setninger, støy ±30 %). Ny: `inline_self` (fib 2,5–3,0× → 1,5×), `just perf-count` (instruksjoner per kjøring mot `docs/reports/perf-instr.txt`). Gjenstår for 5 på ytelse: primes 2,4×, nbody 2,8×, spectral 2,4–2,8× mot vanlig Rust.

**Ekstern vurdering av benchmarken (meldt av Oliver).** Rapporten `docs/reports/full-benchmark.md` (commit `01a0e15`) ble gitt til en annen vurderer. Oliver melder at den ble **bestått, med karakter 5**, og at jeg får **lekse til senere**: rette de gjenstående punktene. Selve vurderingen og leksen er gitt muntlig til Oliver, ikke skrevet i repoet. Jeg har derfor ikke detaljene. Til nå regnes leksen som listen i `full-benchmark.md` §8 (primes eierskaps-/grensesjekk, nbody/spectral løkke-invariant hoisting og aliasanalyse, ARM64 på maskinvare, AOT i CLI med typet lowering). Oliver må si fra hvis leksen er noe annet. Karakteren 5 er ikke satt av min egen ferske underagent, så P4 i milepælen regnes som bestått etter Olivers ord, men ikke som regraderet av en underagent.

**D154 (ARM64).** Oliver spurte om ARM64 kan gå på GitHub. Ja: ny jobb `.github/workflows/arm64-native.yml` (`ubuntu-24.04-arm`). Første kjøring feilet i `bool_arrays.varde` («out of bounds memory access»). Jeg installerte qemu-user og kryss-kompilator i skyen og kjørte ARM64-testene lokalt: feilen ble gjenskapt, avgrenset (uten optimalisering riktig; `inline_fast_paths` av riktig; samme IR på x86 riktig), og sporet til `encode_memory_copy`/`encode_memory_fill`: en spilt operand leses via `x9`, som allerede holdt destinasjonen. Rettet (x9 lastes sist), ny jit-test som feiler uten rettelsen, `just arm64-qemu` lagt til. x86-jobben krevde «8 passed», men harnessen har 9 tester; tallet er rettet. Hele `varde-aot` er grønn for ARM64 under qemu.

**D155 (V11.1, Float-parsing).** `Float("...")` er nå riktig avrundet: hurtigsti for ≤ 15 siffer og eksponent ≤ 22, ellers eksakt storttall (division bit for bit, avrunding til nærmeste jevne). For stor tekst gir `nil` (var uendelig). Tester: `float_parse.rs` (ca. 440 tekster mot Rust, lange tekster), stage0-proben er blitt `float_parse_is_exact`; planta feil (`>` til `≥`, klistrete bit av) fanget. Fant og rettet en feil i `coalesce_locals` (lokal som først skrives i en `if`-gren delte plass med en annen; ny enhetstest). Speilet i `compiler/rt.varde` og `compiler/opt.varde`; `rt_varde` ok (51 funksjoner), workspace-tester grønne. Skriving av `Float` er uendret (D24, 15 sifre); `-0.0` og `Float32` tas i V11.3.

**D156 (V11.2).** `UInt64("...")` leser hele området (`rt_parse_uint`), og `UInt64(x)` på en `Float` fra 2^63 til like under 2^64 virker (trunc av x − 2^63, øverste bit satt). Test først (feilet), planta feil fanget, speilet i `compiler/rt.varde` og `compiler/lower_call.varde`, nytt korpusprogram `tests/run/uint64_numbers.varde` (55 filer). Stage0-proben er blitt `uint64_parse_full_range`.

**D157 (V11.3).** `Float32` skrives med færrest sifre (1–9) som leses tilbake likt, `-0.0` med fortegn; `Float` er uendret (D24). 3000 verdier mot Rusts korteste sifre; fant at toerpotenser trenger den andre kandidaten. Speilet i Varde (rt og lower_expr), planta feil fanget. `structural_eq.expected` endret (`0.1`).

**V11.3 verifisert.** Workspace-tester (--no-fail-fast) grønne og `just bootstrap` ok: stage1 = stage2 = stage3 = 1 007 860 byte, 86 moduler, 0 forskjeller. (Commit `27aff43` har bokstavelige `\n` i meldingen fordi kommandoen måtte kjøres som én streng; den er pushet og kan ikke endres uten force-push.)

**D158 (V11.4).** `==`/`!=` på tupler og tabeller (og struct/enum med tabeller): `Equatable` for `[T]`, `T?` og tupler når delene er det, `eq_fn` for tabeller. Test først (feilet), speilet i Varde (body, lower_text, lower_call), planta feil fanget, to nye feilfiler i `tests/check/err`.

**D159 (V11.5).** `store()`/`små()` følger ett-til-ett-tilordningen for Latin-1, Latin utvidet A, gresk og kyrillisk. Løp (`lo, hi, delta, step`) generert fra Unicode-data i `rt_str_case`, speilet i `compiler/rt.varde`. Test først mot Rusts `char`-tilordning for hvert kodepunkt; planta feil fanget. Bootstrap 1 013 126 byte ×3, 0 forskjeller.

**D160 (V11.6).** Ordbøker med `Bool`/`Char`/struct/enum/valgfri/tuppel-nøkler får hash-indeks (hash-funksjon per type via tabellen), og `sortert()` er stabil flettesortering i kjøretiden (`rt_sort`). Test først (forhold mellom størrelser); planta feil fanget. Kjøretiden har 55 funksjoner. Bootstrap 1 025 262 byte ×3, 0 forskjeller.

**D161 (V11.7).** `mut fn` på protokollverdi (dispatcheren gir den nye boksen tilbake) og `a?.m()` med `mut fn` (`chained_mut_call`); rettet også `a?.m()` på metode uten resultat (ugyldig modul før). Test først; planta feil (gammel boks ikke sluppet) fanget. Bootstrap 1 027 626 byte ×3, 0 forskjeller.

**D162 (V11.8).** `Sequence<Element>` er en generisk protokoll med `neste()`; kravene sjekkes for brukerens egne typer og `for` virker over alt som er `Sequence`. Speilet i Varde, planta feil fanget, to nye feilfiler, korpus 59 filer.

**D163 (V11.9).** Probe av alle uttrykkstyper under `try` fant en ekte lekkasje: `try` foran hele kallet dekket ikke argumentene som allerede var laget (`has_try` så bare etter eget `try`). Rettet med `try_depth` i `Fx`; speilet i Varde; planta feil fanget; ny kjøretest `throw_covered`, korpus 60.

**D164 (V11.10).** Avbrytelse av oppgaver: ventelister eier ikke lenger oppgavene, `task_drop` kjører en startet og ventende oppgave en gang til i avbrutt-modus (`await` kaster `Avbrutt`, `defer` kjører), rotoppgaver (UI-hendelser, tjenestens pump) holdes i live til de er ferdige. Speilet i Varde; seks nye tester i `cancel.rs`; planta feil fanget. Alle eksisterende tester (workspace) uendret grønne.

**D165 (V11.11).** `diagnostic_report` i Varde er en port av `Diagnostic::report` (vindu, tab og kontrolltegn, markør, forslag), engelsk og norsk. Alle feilfilene (over 600 kilder) gir lik tekst som Rust i begge språk; bootstrap-kjeden sammenligner nå rapportene.

**D166 (V11.12).** Direktivet i første linje kan nå ha språkversjon: `#versjon 11`, `#version 11` eller `#språk norsk versjon 11`. Versjoner 1 til 11 godtas, alt annet i versjonsdelen gir E0015, resten av feil direktiv gir E0004 som før. Bare en markør, ingen oppførsel endres per versjon. Speilet i Varde-leksikaleren og katalogen; 11 parse-filer.

**D167 (V11.13).** `comptime` kjøres nå ved kompilering for tall, `Bool` og `Char`: uttrykket blir en egen IR-funksjon, og når modulen er ferdig kjører en tolk over IR-en (Rust `comptime.rs`, Varde `compiler/comptime.varde`) den på startminnet og bytter kallet med konstanten. Grenser: 10 000 000 instruksjoner og 250 åpne kall. Feil i koden stopper kompileringen: deling på null E0310, for lang kjøring E0311, lokale variabler E0312, overflyt E0313, sjekk som feilet E0314, kastet feil E0315. `String`, lister og strukter er ikke med ennå. Mirror-testen `varde_comptime_matches_rust` (17 programmer) sammenligner IR og feil mellom Rust og Varde; planta feil i begge tolkene ble fanget.

**D168 (V11.13, funn).** En test av en avbrutt oppgave som venter på `første(a, b)` viste et lekkasjefeil: `task_drop` kjørte et steg i den avbrutte oppgaven, og ryddingen der slapp en annen oppgave, som nullstilte feilregisteret (`err`) i `async_exit`. Den første oppgaven leste da `err == 0` og mistet `Avbrutt`-objektet (ett objekt per runde). Rettet ved at `task_drop` lagrer og gjenoppretter `err` (Rust og Varde). Samtidig: grensetester for `comptime` (250 000 løkkerunder går, 400 000 gir E0311; 248 kall går, 249 gir E0311), en `Char`-test, og `varde fmt` beholder språkversjonen.

**D169, D170 (V11, funn fra vurdering 3).** `t += try f()` frigjorde den gamle verdien to ganger (D169; `take_copies`, `w1`–`w7`), og `fn f<S: Sequence<Int>>` godtok en `Sequence<String>` (D170; `conformance_args`, E1087 med typeargumenter). Dessuten: de to tomme `comptime`-tilfellene i `lower_varde.rs` (rå streng med `\\(`) er rettet, grensetilfeller (248/249 kall, 250 000/400 000 runder) og en flyttallstest for `F64Nearest` er lagt til, spesifikasjonens §7-eksempel kompilerer, og `spec_snippets_parse` typesjekker nå alle blokkene. `try?` svelger `Avbrutt` (dokumentert i spec §8 og STUBS).

**D171 (V11, funn fra vurdering 4).** `alloc` gir minst 8 byte nyttelast (en blokk uten nyttelast fikk `free` til å skrive fristed-lenken inn i neste blokks hode), `c.items.append(try f())` frigir nå eieren og kopien hvis argumentet kaster, og `d[nøkkel] = verdi` rydder verdien hvis nøkkelen kaster. Speilet i Varde; planta feil for alle tre fanget (`zero_payload`, `throw_covered`). Bootstrap: 1 081 040 byte, 94 moduler, 644 avvisninger, 0 forskjeller.

**Dokumentasjonsvurderinger (V11).** Fire snevre vurderinger etter runde 5 ga 4 hver gang (8 → 9 nativtester, README-selvmotsigelser, guideeksempler som ikke kompilerte, foreldede statustekster, uklare tagger); alle funn rettet, og `guide_snippets_type_check` ble lagt til. Siste rettelse er ikke vurdert på nytt; en ny uavhengig vurdering av alle dokumenter tas ved V12-rapporten.

**Vurdering 4 og 5 (V11).** Runde 4 ga 4/4/4/4/5 (alt rettet i D171), runde 5 ga 5/5/5/4/5 med dokumentasjon som svakeste punkt. En egen, smal dokumentasjonsvurdering ga 4 igjen og fant 18 punkter (feil tall, utdatert spec-grammatikk, påstander uten test, utdaterte STATE/ROADMAP/README/AGENTS, guidenes comptime-eksempler). Rettet i teksten og med tre nye tester (`float_parse`, `comptime`, `cancel`).

**V12.1.** LSP: `textDocument/documentSymbol` (tre med medlemmer og enum-tilfeller, UTF-16-posisjoner) og `workspace/symbol` (delstreng uten store/små bokstaver over åpne filer). Test først (feilet); planta feil (feil symbolslag, søk som skiller store og små bokstaver) fanget og rettet.

**V12.2.** LSP: `textDocument/references` (med `includeDeclaration`) og `documentHighlight`, med samme navneoppslag som `rename` (en skyggende lokal er en annen deklarasjon). Fant og rettet at markøren på første bokstav i et navn ikke fant ordet (`word_at`), og at en parameter ikke ble funnet fra sin egen deklarasjon (`resolve_site`); det forbedrer også hover, definisjon og rename. Planta feil (ingen sjekk av deklarasjonen) fanget.

**V12.3.** LSP: `textDocument/formatting` gir én redigering over hele filen med samme tekst som `varde fmt` (ingen redigering hvis filen allerede er formatert eller har syntaksfeil). Testen kjører alle 85 filer i `examples/` og `tests/run`. `rangeFormatting` ble ikke laget: formatteren arbeider på hele filer, og en delvis formatering ville gi en annen tekst enn `varde fmt` (planen er rettet). Planta feil (avkortet tekst) fanget.

**V12.4.** LSP: `signatureHelp` (aktiv parameter etter komma og etter navngitt argument; bare funksjoner i samme fil) og `semanticTokens/full` fra lexeren (nøkkelord, typer, funksjoner, variabler, tall, tekst og kommentarer; tokens over flere linjer deles per linje; lengder i UTF-16). Testen sjekker alle 85 programmer for sortering, ingen overlapp og ett tall-token per tallbokstav. Testhjelperen `run` skriver nå til serveren fra en egen tråd (ellers fylles begge rørene og testen henger). Planta feil (byte-lengder, alltid første parameter) fanget.

**V12.5 (D173).** `varde check` og LSP-en viser nå E0310–E0315: etter typesjekken lavereres programmet (bare om kilden har `comptime`), og kun `comptime`-feil beholdes. Tester: fem koder med spenn og melding lik `build`, `varde check` med utgangskode og norsk tekst, og LSP-diagnostikk med kode og posisjon.

**V12.6 (D174).** `varde build --debug` skriver seksjonen `varde.debug` (WASM-indeks, navn, fil, linje, kolonne, parameternavn per Varde-funksjon) og bygger uten optimalisereren. `varde_cli::debuginfo::read` leser den. Tester: riktige navn, linjer og parametre og at indeksen peker på en funksjon med riktig antall parametre, ingen seksjon uten flagget, og samme utdata fra alle programmene i `examples/` og `tests/run`. Planta feil (indeks uten importer) fanget. Ny felt `Module.debug` måtte føres inn i to testbyggere.

**V12.7 (D175).** `varde profile fil.varde [--top N]` (norsk og engelsk tabell): kall, egne og totale instruksjoner per Varde-funksjon og én rad for kjøretiden. Tellerne ligger i `varde-wasm` (`Profile`) og drives av dybden på kallstakken. Tester: eksakte kallantall (inkludert rekursjon), at `main` totalt = alle instruksjoner, at ingen total overstiger summen, lik tabell ved to kjøringer, trap gir fortsatt tall, og kommandoen. Planta feil (rekursjon telt flere ganger) fanget.

**V12.8 (D176).** `varde debug fil.varde [--script fil]`: brytepunkt, steg inn/over/ut, fortsett, tilbakesporing og lokale verdier på funksjonsnivå, norsk og engelsk. Motoren har `enable_debugger`, `set_breakpoints`, `debug_start`, `debug_resume`, `frame_locals`. Testene (`tests/debug.rs`, 8) fester utskriften, sjekker at utdata er lik `varde run` for alle eksempler og `tests/run`, og at stopp fungerer i funksjoner kalt gjennom standardbiblioteket. Plantet feil i retur-dybde (`<` til `<=`) fanget av to tester; `<=` til `<` ved innstigning er ikke observerbar (likeverdig mutant, siden steg alltid stopper på retur før en søsken-inngang på samme dybde).

**V12.9 (D177).** `varde dap` (`crates/varde-cli/src/dap.rs`), 5 tester i `tests/dap.rs`: samme scenario som V12.8 gir samme stakk og verdier, steg inn/over/ut, trap, feilsvar, og ekte stdio. Plantet feil i variablesReference og stoppårsak fanget; gjenopprettet. `debug::Session` fikk en strukturert API (`advance`, `stack`, `variables`), og tekstutskriften bruker den.

**V12.10–V12.11 (D178).** `editors/vscode/` (manifest, grammatikk, språkkonfigurasjon, `extension.js`, README) og `tests/vscode.rs` (5): grammatikk mot lexerens ord, manifestet peker på filer som finnes, `lsp`/`dap` finnes og avslutter uten inndata. `varde check`/`fmt` på mapper og `check --json` med `tests/folders.rs` (5) og `varde_cli::expand_sources`. Plantede feil (manglende ord i grammatikken, feil filsti i manifestet, mapper hoppet over, feil linje i JSON) ble fanget og gjenopprettet. `varde_syntax::reserved_words` er ny og brukes bare av verktøy.

**V13.1–V13.7 (D179).** Pakkebehandler uten språkendring: `semver`, `sha256`, `manifest`, `registry`, `resolve`, `lockfile` og `deps` i `varde-cli`; kommandoene `install`, `update`, `add`, `tree`, `publish`; `build`/`run` på en mappe med `varde.pkg`. Tester: `deps_basics` (5), `manifest` (6), `registry` (10), `resolve` (8), `lockfile` (7), `deps_build` (17). Etter to vurderinger ble stinavn, symlenker, sti-avhengigheter i registeret, norske meldinger, `tree` (skrev låsefilen), `--locked` uten avhengigheter og et register inne i pakken rettet; se `docs/reports/v13.md`. Plantede feil fanget og rettet: padding i SHA-256, kravtyper, felter i manifestet, sjekksumgrenser (en fil som etterligner rammen til neste), overskriving, oppløsning (min i stedet for maks, `any` i stedet for `all`, syklusdeteksjon, to kilder), lås (`check_unchanged`, `--locked`), rettighetsregelen og kollisjon. Funnet underveis: kontrollen av `uses` i en avhengighet var overflødig (bare app og tjeneste har `uses`), og ble fjernet i stedet for å stå uten test.

STATUS: CONTINUE
