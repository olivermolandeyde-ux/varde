<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Beslutninger

## D1 – WASM-runtime som testverktøy i V0–V5
Alternativer: (a) `wasmi` som Rust-avhengighet, (b) `wasmtime` som Rust-avhengighet, (c) Node.js som ligger på maskinen, (d) skrive egen tolk allerede nå.
Valg: **(a) `wasmi` 2.0.0**. Ren Rust-tolk, liten, rask å bygge, og vertsfunksjonene kan skrives i Rust i `varde-host-mock`. (b) er mye tyngre å bygge. (c) krever JS-lim og et ekstra verktøy. (d) er V6 sin jobb. `wasmi` fjernes når `varde-wasm` tar over i V6.

## D2 – Fuzzing uten cargo-fuzz
Alternativer: (a) `cargo-fuzz`/libFuzzer, (b) egen deterministisk fuzzer som vanlig test, (c) `proptest`.
Valg: **(b)**. (a) krever nightly-kompilator og installasjon, som bryter låst verktøykjede og «ikke installer uoppfordret». (c) er en ny avhengighet for noe 60 linjer løser. Fuzzeren har fast frø, tre strategier (rå bytes, token-suppe, muterte gyldige programmer) og sjekker to ting: kompilatoren krasjer aldri, og alt den godtar er en gyldig modul. Svakhet: ikke dekningsstyrt. Vurderes på nytt i V2 og V6.

## D3 – `print` og standardloggen
Alternativer: (a) `print` uten håndtak, (b) `print` skriver til et standard logg-håndtak (nr. 1) som alle apper får ved start, (c) ingen `print`, kun `logg.skriv(...)` med eksplisitt håndtak.
Valg: **(b)**. Kontrakten sier at alt går via håndtak, så (a) er ute. (c) gjør hello world tungvint. Verten sjekker håndtaket, så regelen håndheves også under kompilatoren.

## D4 – Arkitekturen vi ikke kjører på (gjelder V7)
Maskinen er ARM64 macOS, og `qemu-user` finnes ikke på macOS. Avgjøres i V7. Kandidater: x86-64-kode kjørt via Rosetta 2, eller `qemu-system-x86_64` (finnes på maskinen) med en minimal testkjerne. Testen skal ikke svekkes.

## D5 – Verktøykjede
Låst til Rust 1.99.1, samme som `tindr-os`, slik at krates som flyttes dit bygger likt.

## D6 – Hvor SPDX-linja står
Alle kildefiler og konfigurasjonsfiler (`.rs`, `.toml`, `.varde`, `.vapi`, `justfile`) har SPDX-linje. Markdown har den som HTML-kommentar på første linje (i `STATE.md` på siste linje, fordi første linje er låst av loopen). Unntak: `AGENTS.md` (skal være ordrett), fasitfiler (`.expected`, innholdet er testdata) og `Cargo.lock` (generert). Repoet som helhet er Apache-2.0 via `LICENSE`. (Lisensen er endret av D100; regelen om SPDX-linjer står.)

## D7 – Språk i spesifikasjonen
`docs/spec.md` skrives på engelsk fordi den ligger tett på koden og leses av verktøy og agenter. Norsk språkguide og utviklerdokumentasjon på begge språk kommer i V9. Kontrakten (`docs/tindr-api.md`) er på norsk fordi OS-agenten leser den sammen med `FOR-TINDR.md`.

## D8 – Setningsslutt og blokker
Alternativer: (a) semikolon påkrevd, (b) linjeskift avslutter setninger som i Swift/Go/Kotlin, (c) innrykk som i Python.
Valg: **(b)**, med valgfri `;`. Et uttrykk fortsetter over linjeskift inne i `()`/`[]`, etter en binær operator, og når neste linje starter med `.` eller `?.`. En blokk har verdien til sitt siste uttrykk (som Rust), så `if` og `match` kan brukes som uttrykk uten egne regler.

## D9 – Argumentnavn
Alternativer: (a) Swift-regler med ytre og indre navn og `_`, (b) posisjonelle argumenter der navnet kan skrives (`avstand: .m`), og parametre med standardverdi kan hoppes over, (c) bare posisjonelle.
Valg: **(b)**. Det gir `Kolonne(avstand: .m)` og `Tekst("...")` fra målsyntaksen uten ekstra regler å lære.

## D10 – Norske alias
Alternativer: (a) alle norske alias alltid reservert, (b) norsk modus slås på per fil/pakke, (c) ingen alias utover målsyntaksen.
Valg: **(b)**. `app`, `vis`/`view`, `tjeneste`/`service`, `melding`/`message` og `komponent`/`component` er kontekstuelle ord som alltid virker (de står i målsyntaksen). Resten av de norske aliasene (`funksjon`, `hvis`, `ellers`, …) gjelder bare i filer som starter med `#språk norsk`, så de ikke stjeler navn fra andre. `varde fmt` kan oversette mellom modusene.

## D11 – Blokkering i UI-kode
Alternativer: (a) utlede «blokkerende» automatisk gjennom hele kallgrafen, (b) eksplisitt farge: `blocking fn`, som bare kan kalles fra andre `blocking fn` og fra `tjeneste`-kode, (c) ingen blokkerende API i det hele tatt.
Valg: **(b)**. Regelen er lokal, rask å sjekke og lett å forklare i en feilmelding («kall den med `await` på asynkron variant, eller flytt til en tjeneste»). (a) gir feil langt fra årsaken; (c) gjør enkle systemtjenester tungvinte.

## D12 – Capabilities
Ingen omgivende myndighet: ingen global funksjon gjør I/O. En app/tjeneste lister rettighetene sine med `uses navn: Type`, som blir manifestet. Håndtak-typer (`Files`, `Net`, `Camera`, …) har ingen konstruktør og kan ikke lages fra tall; de kan bare mottas, sendes videre og snevres inn (`filer.mappe("notater")`). Unntak: standardloggen (`print`), som alle får. Bonus: en funksjon uten håndtak-parametre kan ikke påvirke verden, og kan derfor kjøres i `comptime`.

## D13 – Navn i standardbibliotek og UI
Alternativer: (a) bare engelske navn (`append`, `Column`), (b) bare norske (`leggTil`, `Kolonne`), (c) norske navn med engelske alias for alt offentlig.
Valg: **(c)**. Målsyntaksen i `AGENTS.md` bruker `Kolonne`, `Tekst` og `Knapp`, så norske navn må finnes. Engelske alias gjør språket brukbart for andre og koster lite (en tabell). Listen låses i V5.

## D14 – Høydegrense i stedet for bare dybdegrense
Venstreassosiative kjeder (`a + b + c`, `a.b.c`) gir et tre som er like høyt som kjeden er lang, uten at parseren bruker stack. Da hjelper ikke nøstingsgrensen (100). Alternativer: (a) større stack i en egen tråd, (b) grense per kjede, (c) måle faktisk trehøyde.
Valg: **(c)**, grense 1000. (a) virker ikke når kompilatoren selv skal kjøre som WASM (V9). (b) stopper ikke kjeder inni kjeder. Høyden måles mens treet bygges, så alle senere rekursive pass er trygge.

## D15 – Meldinger til tjenester kan alltid feile
Alternativer: (a) et kall til en krasjet tjeneste stopper også den som kalte, (b) kallet prøves automatisk på nytt, (c) alle meldingskall er `throws` sett fra den som kaller.
Valg: **(c)**. (a) lar én feil velte hele systemet. (b) skjuler at en melding kan ha blitt utført to ganger. Med (c) må feilen håndteres der den oppstår (`try`), i tråd med resten av feilmodellen.

## D16 – Stack i debug-bygg
Parseren er rekursiv. Målt ved dybde 99: debug-bygg trengte opptil 2,3 MB stack (ca. 23 KB per nivå), release 384 KB. Testtråder har 2 MB, så debug-testene krasjet da `Diagnostic` vokste litt. Alternativer: (a) lavere dybdegrense, (b) større stack for tester (`RUST_MIN_STACK`), (c) `opt-level = 1` for `varde-syntax` i dev-profilen, (d) skrive om parseren uten rekursjon.
Valg: **(c)**, målt til maks 448 KB. (a) svekker språket for å dekke over en byggeinnstilling. (b) skjuler problemet i tester og hjelper ikke andre debug-brukere. (d) er stort og kan vurderes senere. Testen `deepest_allowed_input_fits_in_one_mebibyte_of_stack` krever at det dypeste lovlige inndata får plass i 1 MiB, som er standardstacken i en WASM-modul (viktig for V9).

## D17 – Hvordan `varde fmt` virker
Alternativer: (a) skrive ut syntakstreet på nytt (som rustfmt), (b) skrive ut tokenene på nytt med faste regler for mellomrom og innrykk, og beholde forfatterens linjeskift (som gofmt), (c) bare rette innrykk.
Valg: **(b)**. Kommentarer, tallskrivemåte (`1_000`, `0xff`) og strenger beholdes uten ekstra arbeid, og treet kan ikke endre seg fordi tokenene er de samme. Der mellomrom avhenger av betydning (generiske `<>` mot sammenligning, prefiks `-`, `.m` som kortform), legger parseren igjen posisjonsmerker som formatereren bruker. (a) gir automatisk linjebryting, men må flette inn kommentarer i et tre som ikke har plass til dem. (c) er for lite.
Følge: ingen automatisk bryting av lange linjer (gofmt gjør det heller ikke); punktet «linjebrudd ved 100 tegn» i V2-planen utgår. Som sikkerhetsnett parser `fmt` resultatet og nekter å skrive hvis treet ble et annet. Utdata har alltid LF-linjeskift (CRLF gjøres om), fire mellomrom innrykk og ingen tabulatorer.

## D18 – Repoet ligger i en iCloud-synket mappe
`~/Desktop` synkes med iCloud Drive. Det ga 108 konfliktkopier av testfiler («navn 2.varde», alle byte-like originalene) og to kopier inne i `.git`. Kopiene er flyttet ut (ikke slettet). `git fsck` var rent.
Alternativer: (a) flytte repoet ut av Skrivebordet, (b) la byggefilene ligge i `target.nosync` (iCloud hopper over mapper med det navnet), (c) ingenting.
Først ble (b) valgt, fordi det kunne gjøres inne i repoet. Oliver sa ja til (a) 2026-11-15: repoet ligger nå i `~/Developer/varde`, som ikke synkes. `target.nosync` er fjernet igjen; byggefilene ligger i vanlig `target/`. Testen `parse_cases` ville telt konfliktkopier som ekte tilfeller, så nye «* 2.varde»-filer viser seg som feil tall.

## D19 – Håndtak kan deles videre av tjenester
En tjeneste kan sende et håndtak den selv har fått, til den som kaller (`melding gi() -> Clock`). Da kan en app bruke et håndtak den ikke ba om i manifestet sitt.
Alternativer: (a) forby håndtak i meldingssvar, (b) tillate det (delegering), (c) kreve at mottakeren også har `uses` for typen.
Valg: **(b)**. Slik virker capability-systemer: rettigheter gis videre av den som har dem, og spec §7 sier at håndtak kan sendes. Tjenesten som deler, er selv deklarert i appens manifest (`uses t: T`), og Tindr ser hva tjenesten fikk. (c) ville gjort delegering umulig, som er hele poenget med Gates. Følge for Tindr: manifestet viser hva appen ber om direkte, ikke alt den kan få gjennom tjenester; `docs/FOR-TINDR.md` sier fra ved neste kontraktsendring.

## D20 – Hvor standardverdier evalueres
Standardverdien til en parameter evalueres der kallet skjer (som i Swift). Derfor sjekkes den uten tilgang til `self`, og den kan ikke blokkere, vente eller kaste. Ellers kunne en melding med `a: Int = tungBeregning()` blokkere en app som kaller den uten argument.

## D21 – Hvordan verdier ligger i minnet
Alternativer: (a) verdityper flatet ut i lokale variabler og i minne (som Rust), (b) alle sammensatte verdier som pekere til blokker med referanseteller, med copy-on-write for verdityper (som Swifts lister og strenger), (c) en sporende GC.
Valg: **(b)**. Én måte å sende alt på (en `i32`), som gjør generics, closures og protokollverdier enkle, og verdisemantikken holdes ved å kopiere når noen skriver i en delt blokk. (a) er raskere, men gjør kallkonvensjon og monomorfisering mye større. Det kan komme senere for små structs som optimalisering. (c) bryter mål 4.

## D22 – Eierskap i generert kode
Hvert uttrykk gir en eid referanse (+1). Den som tar imot (variabel, felt, argument), eier den. Funksjoner slipper parametrene sine og returnerer +1. Alternativet, lånte argumenter, gir færre tellinger, men krever en analyse av hva som lever lenge nok; det kan legges på som optimalisering når testene viser at grunnformen er riktig.

## D23 – Runtime i modulen
Alternativer: (a) runtime i Rust kompilert til WASM og lenket inn, (b) runtime i Varde, (c) runtime som IR-funksjoner bygget av kompilatoren.
Valg: **(c)**. (a) krever målet `wasm32-unknown-unknown` og en wasm-linker, som ikke finnes på maskinen og må installeres. (b) krever lavnivå-tilgang til minne i språket, som Varde med vilje ikke har. (c) holder alt i kompilatoren og er lett å teste. `varde-rt` beholder ABI og layout som deles med verten.

## D24 – Tekstform for tall
Heltall skrives i titallssystem. Flyttall skrives med opptil 15 gjeldende sifre, nuller bakerst fjernet og minst én desimal (`5.0`, `3.14159`, `0.3` for 0.1 + 0.2). Tall med eksponent under −5 eller fra 16 og opp skrives som `1.5e20`. 15 sifre er det `f64` alltid kan gjengi riktig, så samme tall gir alltid samme tekst. Kortest mulig runde-tur (Ryu) gir færre overraskelser i siste siffer, men er mye mer kode; kan byttes inn senere uten å endre de vanlige tilfellene.

## D25 – Skift
Spec sier at regning aldri går rundt i stillhet, men sier ikke hva `<<` og `>>` gjør. Valg: skift med et negativt antall eller med typens bredde eller mer gir felle (trap), som deling på null. Biter som skyves ut, forsvinner uten felle: et skift er en bitoperasjon, ikke regning, og `x << 1` på `UInt8` skal gi de lave 8 bitene. `>>` er aritmetisk for typer med fortegn og logisk for usignerte.

## D26 – Tekstform for sammensatte verdier
Spec sier at interpolasjon setter inn «tekstformen», men ikke hva den er for lister og andre sammensatte verdier. Valg: lister `[1, 2]`, ordbøker `["a": 1]` (tom: `[:]`), tupler `(1, "en")`, structs `Punkt(x: 1, y: 2)`, enums `sirkel(radius: 1.0)` og `nord`, Optional som verdien eller `nil`. Tekst inne i en samling får anførselstegn (`["a, b"]` og `["a", "b"]` skal ikke se like ut); tekst alene får det ikke. En klasse skrives bare med typenavnet: feltene kan peke tilbake til objektet selv, og da ville teksten aldri ta slutt. Ordbøker beholder rekkefølgen nøklene ble lagt inn i, så samme program gir alltid samme tekst.

## D27 – Feil ved kjøring
En feil som kastes, legges i et globalt feilregister (en `Error`-protokollverdi). Funksjonen går ut som ved `return`, med `defer` og opprydding, og et nullresultat. Etter hvert kall til en `throws`-funksjon sjekker den som kalte registeret og sender feilen videre til nærmeste mottaker: en `do`-blokk, en `try?` (verdien blir `nil`), en `try!` (felle), ellers ut av funksjonen. Alternativet, et ekstra returresultat fra hver kastende funksjon, gir like mye kode per kall, men endrer signaturen til alle kastende funksjoner og funksjonsverdier. Registeret er enklere, og en tjeneste kjører én melding om gangen, så det trenger ikke deles mellom tråder.

## D28 – == og < på egne typer
`Equatable` og `Comparable` er tomme protokoller, så spec sier ikke hva `==` og `<` gjør på en struct eller enum. Valg: strukturelt. To structs eller tupler er like når alle felt er like. To enums er like når de er samme tilfelle med like felt. `<` sammenligner felt for felt i den rekkefølgen de står (leksikografisk), og for enums først tilfellet i rekkefølgen de er skrevet, så feltene. En klasse er lik bare seg selv (samme objekt). Flyttall følger IEEE: et felt med NaN gjør at structen ikke er lik seg selv. En egen `==` eller `<`-funksjon kan ikke skrives ennå (protokollene har ingen krav), så avledet oppførsel er den eneste.

## D29 – Enheter og håndtaksnummer
Kontrakten sier at en app eller tjeneste er én WASM-modul. En fil kan ha flere (en app og tjenestene den bruker), så kompilatoren lager én modul per `app`, per `tjeneste` og for `fn main`; `varde build FIL --enhet NAVN` velger hvilken. Håndtak er tall per modul: 1 er loggen. Valg: en *app* får vinduet (`Ui`) som håndtak 2, så starter `uses`-linjene på 3; en *tjeneste* har ikke vindu, så der starter de på 2. Alternativet (la `Ui` stå som en vanlig `uses`-linje) er mer tungvint, siden alle apper trenger det. Håndtak i Varde er telte bokser med tallet i, med en rydde-funksjon som kaller `*_close` (`dir_close`, `file_close`, `response_close`, `gate_close`) når siste referanse forsvinner.

## D30 – UI-treet
`vis`-blokken blir en funksjon som beskriver hele treet hver gang (`ui_begin` … `ui_commit`); verten sammenligner med forrige tre. Node-id er regnet ut av plassen i treet (foreldrenes id og indeks blant søsknene), så samme plass gir samme id mellom omtegninger. Hendelser registreres med et tall som er indeksen i en tabell av closures som bygges om ved hver omtegning. Å skrive til et `@tilstand`-felt setter et flagg; etter hver hendelse (og hver gjenopptatte oppgave) tegnes treet på nytt hvis flagget er satt. Et felt skrevet gjennom en metode (`liste.leggTil(x)`) teller også.

## D31 – Async som tilstandsmaskin
WASM har ingen koroutiner, så en `async fn` kompileres slik at den kan stoppe og fortsette. Alle lokale variabler ligger i en ramme på heapen mens funksjonen er stoppet. Ved `await` lagres tilstandsnummeret og funksjonen går tilbake til planleggeren (en kø i modulen). Ved gjenopptak kalles funksjonen på nytt med rammen, og alt før gjenopptakspunktet hoppes over: `if`, `match` og løkker går rett inn i grenen som var aktiv, uten å regne ut betingelsen på nytt. Det gjelder bare konstruksjoner som inneholder en `await`; resten kompileres som vanlig. Verdier som venter midt i et uttrykk mens en `await` kjører, legges i lokale først (samme mekanisme som for `try`). Alternativer: en egen CPS-omskriving på AST-nivå (gir mange små closures og vanskelige løkker), eller å kjøre vertens hendelsesløkke nøstet inni `await` (gir feil rekkefølge når flere oppgaver venter). En oppgave som ikke lenger er referert, avbrytes: neste `await` kaster en `Avbrutt`-feil, så `defer` kjører og rammen frigjøres.

## D32 – Meldinger til tjenester
En melding er en forespørsel over en `Gate`: meldingsnummer (i32) og argumentene i et enkelt binært format uten typetegn (begge sider kjenner typene): heltall 8 byte i små-ende, `Float` 8 byte, `Bool` og `Char` 4 byte, tekst som 4 byte lengde + UTF-8, lister og ordbøker som 4 byte antall + elementene, structs og tupler felt for felt, enum som 4 byte tilfelle + feltene, valgfri verdi som 1 byte (0/1) + verdien, håndtak via `gate_attach` (nummeret i strømmen). Svaret har samme format med en statusbyte først (0 = ok, ellers feilkode; ved feil kastet av tjenesten følger feilen som protokollverdi-tilfelle). Tjenesten tar én melding om gangen, også når en melding venter på `await`.

## D36 – Dekoderen leser binærformatet uten å kopiere
WebAssembly-formatet er lengdeprefikset og kan leses forfra og bakover uten å gjette. Alternativer: (a) dekode til en egen eid representasjon med kopierte navn og kode, (b) låne skiver av inndataene (`&'a [u8]`, `&'a str`) og bare samle indekser og immediate-verdier, (c) bruke en tredjepartsdekoder.
Valg: **(b)**. En modul er uforanderlig når den er lastet, så lån koster ingenting og sparer minne i Tindr. Hver feil bærer byte-posisjonen (`offset`) og en `ErrorKind`, og alle lengder sjekkes mot det som er igjen før noe allokeres, så en ondartet modul ikke kan få oss til å reservere minne. (a) dobler minnebruken uten å gjøre noe enklere. (c) bryter originalitetskravet.

## D37 – Instruksjoner avkodes én gang, med immediate-verdier
Alternativer: (a) en enum med én variant per opcode (rundt 200 varianter), (b) én enum med de strukturelle variantene og numeriske operasjoner som en validert opcode (`Num(NumOp)`), (c) beholde bytes og tyde dem under kjøring.
Valg: **(b)**. Kontrollflyt, kall, lokale/globale, minne og konstanter trenger hver sin form uansett; de 128 numeriske operasjonene (0x45–0xC4) har samme form (ingen immediate) og får type og semantikk i validatoren og tolken. (c) gjør tolken treg og feilutsatt. (a) gir mye repetisjon uten å gi noe, siden validatoren uansett må ha en tabell per opcode.

## D38 – Validator først, så tolk, uten vertsrekursjon
Alternativer: (a) validere og kjøre i ett gjennomløp, (b) validere hele modulen ved lasting og så tolke den validerte listen, (c) ikke validere, og la tolken oppdage feil underveis.
Valg: **(b)**. Tindr skal ikke kjøre en modul som ikke er gyldig, og en modul lastes én gang men kjøres mange ganger. Tolken bruker en egen stakk for kallrammer, så dyp rekursjon gir en vekst som kan måles og stoppes, ikke vertsstack. (a) gir dårligere feil (først ved kjøring) og blander to ansvar. (c) gjør «gyldig modul» udefinert og gir feller der spesifikasjonen krever avvisning.

## D39 – Vertsgrensen som trait i motoren
`varde-wasm` skal ikke kjenne Tindr. Alternativer: (a) motoren tar en funksjonspeker per import, (b) motoren tar en `Host`-trait med importoppslag og minnetilgang, (c) hver bruker limer inn sin egen importtabell i kopiert motorkode.
Valg: **(b)**. `varde-host-mock` og Tindr implementerer samme trait; testene bruker den ekte vertskoden fra V5, så det som testes er kontrakten, ikke en attrap. (a) gir én peker per import og ingen sted å holde tilstand. (c) er kopiering.

## D40 – Offisielle spesifikasjonstester uten tredjepart
Roadmapen krever at de offisielle WASM-spesifikasjonstestene passerer. De ligger som `.wast` (WAT med assertions). Alternativer: (a) en tredjeparts `.wast`-leser, (b) skrive egen leser og eget WAT-skript i testkoden (std, ikke i kraten), (c) bare bruke modulene Varde selv lager.
Valg: **(b)**. Korpusen er ren testdata, som `docs/third-party.md` fører opp med lisens; leseren er vår egen, i testkoden, og dekker bare det korpusen bruker (`module`, `assert_return`, `assert_trap`, `assert_invalid`, `assert_malformed`, `invoke`, `register`). (a) bryter originalitetskravet for kode vi leser og lærer av. (c) gir ingen uavhengig sjekk av validatoren og tolken.

## D34 – Blokkerende vertsfunksjoner og hvordan de feiler
En `blocking fn` i kontrakten returnerer når den er ferdig, uten `resume`, så den har ingen statuskanal som `async fn`. Alternativer: (a) et eget feilregister i modulen som verten skriver til, (b) negative resultater der `-status` er feilkoden, (c) blokkerende funksjoner kan ikke feile.
Valg: **(b)**. Det krever ingen ekstra eksport og ingen delt tilstand, og `file_size_now`/`file_read_now` (kontrakt 0.3) bruker det: et negativt resultat er `-status`, med samme koder som `resume`. Da blir `VertsFeil` den samme feilen uansett om kallet var asynkront eller blokkerende, og `try fil.lesAltNå()` kaster `finnesIkke` når filen mangler. (c) er uærlig: en fil kan mangle. (a) ville gjort verten avhengig av rekkefølgen mellom to kall.

## D35 – Avbrytelse av oppgaver utsettes
Spec §8 og D31 sier at en oppgave som ikke lenger er referert, avbrytes ved neste `await`, slik at `defer` kjører. I V5 blir en slik oppgave frigitt uten at `defer` kjører; minnet blir riktig (`leaks::tasks_and_services_free_everything`).
Alternativer: (a) utsette det til V6 og føre det i `docs/STUBS.md`, (b) bygge avbrytelse nå, (c) fjerne løftet fra spec.
Valg: **(a)**. Avbrytelse krever at tilstandsmaskinen kan sendes inn i feilveien ved hvert gjenopptakspunkt med riktig handler-stakk, altså en utvidelse av laveringen som ikke står i roadmapen for V5. (c) svekker språket. Når V6 har egen WASM-motor og kjøretid, tas det der sammen med oppgavekøen, med testen `async::cancel_runs_defer`. Til da står gapet i `docs/STUBS.md`.

## D33 – Mock-verten
`varde-host-mock` får en `Host` som eier modulene og simulerer klokke (testen flytter tiden), filer (temp-mappe), nett (en tabell testen fyller) og tjenester (egne instanser, drepes og startes på nytt etter `restart`-regelen). UI er et tekst-tre som testen leser og trykker på. Gammel `run` for programmer med `main` beholdes.

## D41 – Hvordan x86-64 bevises uten qemu
Maskinen er ARM64 macOS, og `qemu-user` finnes ikke (D4). Alternativer: (a) be Oliver installere qemu, (b) kjøre en egen x86-64-binær under Rosetta 2, (c) skrive vår egen x86-64-emulator for det instruksjonssettet backendene sender ut, som testverktøy, og kjøre ARM64-koden direkte på maskinen.
Valg: **(c)**, kombinert med to ting: hver instruksjon vi sender ut sammenlignes med kjente byte-sekvenser fra manualen, og hele kjøringen sammenlignes med tolken (`varde-wasm`). Emulatoren ligger i testkoden (std er lov der), ikke i kraten, og decoder de samme bytene som den ekte prosessoren ville gjort – den er skrevet uavhengig av koderen, så en feil i én av dem ikke skjules av den andre. (a) bryter «ikke installer uoppfordret». (b) krever `x86_64-apple-darwin`-target, en egen prosess og en egen ABI, og beviser bare at Rosetta kjører binæren, ikke at kodestrengen er riktig. Svakhet: en feil som finnes i både koder og emulator kan slippe gjennom; derfor byte-testene og sammenligningen med tolken. Sier Oliver senere ja til qemu, kjøres samme korpus der i tillegg uten at noen test svekkes.

## D42 – Registerfordeling: lineær skanning, 14 + 14 registre, 8-byte spillplasser
Backendene skal ikke gjøre egen fordeling. `regalloc::allocate` gir hver virtuell register enten en fysisk register eller en plass i rammen. Valg: lineær skanning over levetidsintervaller (ikke graf-farging), fordi det er kort kode, raskt nok for V7 og lett å bevise. Intervallene er konservative: en verdi som er levende over en blokkant utvides til hele blokkene, så vi kan spille for mye, men aldri dele en register mellom to levende verdier. Når registerfilen er full, gir intervallet som slutter sist fra seg registeret (ellers går det nye intervallet til rammen).
- 14 heltalls- og 14 flyttallsregistre er til disposisjon for backendene; resten holdes av som skrapregistre til adresser, konstanter og spilltraffikken.
- Spillplasser er 8 byte og nummereres fra 0; rammen rundes opp til 16 byte. `FrameLayout.slots` er brukt areal, `size` er det justerte arealet.
- `Allocation` har `regs`, `slots`, `intervals` og `types`, så backenden kan slå opp uten å regne liveness på nytt, og testene kan sjekke at to overlappende intervaller aldri får samme register.

## D43 – Kallkonvensjon for x86-64 (og senere ARM64)
Vi eier ABI-en, siden all Varde-kode kalles fra `varde-rt` og aldri fra C. Valg:
- Argumenter pushes høyre-mot-venstre, så argument `i` ligger på `[rbp+16+8i]` i den kalte funksjonen. Enkelt å kode, ingen parallelle flyttinger ved innløpet, og samme regel for 0–6 argumenter. Flere enn seks avvises til ABI-en utvides (se `docs/STUBS.md`).
- Resultater kommer i `rax`, `rdx`, `rcx`, `rsi`, `rdi`, `r8`; opptil seks. Kalle-siden legger dem på stakken og henter dem derfra, så ingen resultatregister kan overskrive et annet på veien til sin plass.
- Alle allokerbare registre er *callee-saved*: prologen pusher dem funksjonen bruker, epilogen popper dem. Da kan registerfordelingen se bort fra kall, og en verdi som er levende over et kall kan aldri ødelegges. Prisen er noen push/pop per funksjon.
- `r15` er instanspeker (`[r15]` = minnebase, globalene fra `[r15+8]`, åtte byte hver), `rbp` er rammepeker, `rax`/`rcx`/`rdx`/`r11` er skrap (divisjon, skifttelling, adresser). Det gir ni allokerbare heltallsregistre (D42 er oppdatert).
- Blokkparametre og returverdier flyttes via stakken (push alt, pop i motsatt rekkefølge). Det koster to stack-operasjoner per kant, men fjerner enhver sykel i en parallell flytting – og en feil der ville vært lydløs.

## D46 – Trap-kontrakten
Alle feller skriver en kode i instansord 3 og hopper til funksjonens trap-stub, som gjenoppretter rammen med den vanlige epilogen og returnerer. Hvert kallssted leser ordet og hopper til sin egen stub, så en felle forplanter seg utover som en retur, og verten leser koden etter det ytterste kallet. Kodene: 1 minne utenfor grensene, 2 `unreachable`, 3 divisjon på null, 4 heltallsoverløp (`INT_MIN / -1`), 5 stakken er brukt opp.
Instansord 2 er stakkgrensen (0 = ingen grense). Prologen sammenligner `rsp`/`sp` med den, så løpsk rekursjon feller i stedet for å gå i vakt-siden. Globale verdier starter dermed på ord 4 (byte 32).
Ingen fysisk register er reservert for fellekoden, så begge backendene beholder ni allokerbare heltallsregistre; prisen er én lesing og én forgrening per kallssted.

## D47 – Indirekte kall
Instansen har to ord til: 4 er adressen til kalltabellen og 5 er lengden. Hver oppføring er 16 byte – en typeindeks og en kodeadresse – og fylles av kjøretiden, som kjenner både modulens element-segmenter og hvor koden ligger. Koderen sjekker indeksen mot lengden (felle 6) og oppføringens typeindeks mot signaturen (felle 7) før den hopper til adressen. Globale verdier starter dermed på ord 6 (byte 48).
Typeindeksen er modulens egen typeindeks, ikke en hash: begge sider av sammenligningen kommer fra samme modul, så det er nok, og det koster ingen oppslag i kjøretiden.

## D48 – Instanslayout og tabell
`varde-aot` har fått `runtime::layout`, som fyller instansen fra en validert modul: minnebase og -størrelse, stakkgrense (0 = ingen), fellekode, tabelladresse og -lengde, og globale initialverdier fra ord 6. Data-segmentene kopieres inn i minnet, og kalltabellen bygges fra element-segmentene med absolutte adresser (`code_base + offset * stride`, der stride er 1 for x86-64-byte og 4 for ARM64-ord).
Verten eier minnet og koden og oppgir adressene; `varde-aot` tar aldri stilling til `mmap`, sider eller `malloc`. Tabellen ligger i en egen `Vec` som `Layout` holder på, så pekeren i instansen forblir gyldig så lenge layouten lever.

### D49 – Flyttall på ARM64
`f64` har fått egne registre: `d6`–`d19` er allokerbare og `d0`–`d5` er reservert for resultater, av samme grunn som `x0`–`x7` ikke er allokerbare – epilogen gjenoppretter de lagrede registrene etter at resultatene er skrevet. `d30` og `d31` er skrape.
Flyttall går på stakken som bitmønster, 8 byte per verdi (også `f32`, når den kommer), så rammen og argumentoverføringen er den samme som for heltall. `f64.lt` og `f64.le` sammenlignes med operandene byttet om, slik at `GT`/`GE` blir falske for NaN; `eq` og `ne` virker direkte fordi `fcmp` setter `Z=0` når paret er uordnet.
`f32` og hele x86-64-flyttall er fortsatt avvist med `Unsupported`, ikke stilltiende feilkodet.

### D50 – Flyttall på x86-64
Ingen SSE-register er allokerbar: hver flyttallverdi ligger i rammen, og hver instruksjon henter operandene inn i `xmm14` og `xmm15`. Da trengs ingen redning av SSE-registre i prologen eller epilogen, og enkeltverdier koster to `movsd` ekstra. Resultatene kommer tilbake i `xmm0`–`xmm5` og går via stakken, som heltallsresultatene.
`abs` og `neg` gjøres med `andpd`/`xorpd` mot en maske som bygges med `mov imm64` + `movq`, så ingen konstanttabell trengs i kjøretiden. `min`/`max` er en liten grein: `ucomisd` skiller mindre, større og likt, og for likt velger `orpd` (min) eller `andpd` (max) riktig fortegn på null. Sammenligningene bruker `setcc` pluss paritetsflagget: `ucomisd` setter CF og ZF også når paret er uordnet, så `eq`, `lt` og `le` maskes med `setnp`.
`f32` og konverteringene er fortsatt avvist med `Unsupported`.

### D51 – Kall av importerte funksjoner
Importerte funksjoner kalles gjennom en tabell hvis adresse står i instansord 6. Hver oppføring er adressen til en vanlig C-funksjon `extern "C" fn(instans: *mut u64, a0..a4: u64) -> u64`, så verten kan skrive den i Rust eller C uten omslag: x86-64 tar instansen i `rdi` og verdiene i `rsi`, `rdx`, `rcx`, `r8`, `r9`; ARM64 i `x0` og `x1`–`x5`. Resultatet kommer i `rax`/`x0`.
Hodet vokste derfor fra seks til sju ord, og globalene flyttet fra byte 48 til 56 (kontrakt 0.4). Argumentene går via stakken begge steder, så en verdi som bor i et argumentregister ikke ødelegges før den er lest.
Grensene er fem argumenter og ett resultat, og flyttall avvises: Varde-kontrakten bruker `i32`/`i64` og høyest én returverdi, så det dekker `api/*.vapi`. Utvides når en vertsfunksjon trenger mer.
Emulatoren i `crates/varde-aot/tests/emu.rs` kaller ekte Rust-funksjoner: adresser i vertsområdet (over `0x0100_0000_0000`) slås opp i en tabell med lukninger i stedet for å hoppes til.

### D52 – `memory.grow` og vekstkroken
Verten eier minnet (D48), så generert kode kan ikke utvide det selv. `memory.grow` kaller derfor en krok hvis adresse står i instansord 7, med signaturen `extern "C" fn(instans: *mut u64, delta: u64) -> u64`: kroken returnerer gammel størrelse i sider og oppdaterer ord 0 og 1. Er ord 7 null, gir `memory.grow` -1, som spesifikasjonen tillater.
Hodet er dermed åtte ord, og globalene starter på byte 64 (kontrakt 0.5). Alternativet – en allokator inne i generert kode – ville krevd at koden kjente allokeringens opprinnelse og kunne `realloc`e den, som ikke er mulig uten verten.
Testene viser begge sider: x86-64-emulatoren lar kroken utvide minnet og sjekker at `memory.size` følger med, og ARM64-testen reserverer fire sider på forhånd, vokser til tre og skriver og leser på en adresse som bare er gyldig etter veksten.

### D53 – Tallkonverteringer mellom heltall og `f64`
Begge backendene koder `i32.trunc_f64_s/u`, `i64.trunc_f64_s/u`, `f64.convert_i32_s/u`, `f64.convert_i64_s/u` og `reinterpret` (0xBD/0xBF som bitflytt). `f32`-variantene avvises fortsatt med `Unsupported`.
Truncering kan ikke overlates til maskinen: ARM64 `fcvt*` metter til endepunktene og x86 `cvttsd2si` gir «indefinite», mens spesifikasjonen krever felle. Hver av de fire feller derfor på NaN og på verdier utenfor målet (fellekode 4, `TRAP_INT_OVERFLOW`) før konverteringen kjøres. Grensene er halvåpne og sjekkes med `ucomisd`/`fcmp` mot -2^31, 2^31, -1, 2^32, -2^63, 2^63, -1 og 2^64.
Den usignerte 64-bits trunceringen konverterer i to steg: verdier over 2^63 trekkes fra først, konverteres, og signbiten legges tilbake med `xor` mot `i64::MIN`.
Usignert 64-bits til `f64` går via `(x >> 1) | (x & 1)` og en dobling, fordi `cvtsi2sd`/`scvtf` bare tar fortegnede verdier. Det gir riktig avrunding også for de øverste verdiene.
En felle skrives der den oppdages: `trap(...)` lagrer koden og hopper til funksjonens utgang, så hver grensesjekk hopper over sin egen `trap`-sekvens når verdien er lovlig. Å hoppe rett til den felles utgangsetiketten ville hoppet forbi lagringen.

### D54 – Enkelpresisjon og `copysign`
`f32` deler hjem med `f64`: samme 8-byte rammespalte og samme allokerte flyttallregister, men bare de lave 32 bitene betyr noe. På ARM64 er `s`-registeret den lave halvdelen av `d`-registeret med samme nummer, så allokatoren trenger ingen egen klasse; på x86-64 ligger verdien i rammen og går gjennom `xmm14`/`xmm15` med `movss`. Derfor er prolog, epilog, blokkparametre, kallargumenter, resultater og globale verdier uendret – bare aritmetikken, sammenligningene og last/lagring bytter til enkelpresisjonsformer.
Enkeltpresisjon kodes med de ekte `ss`-/`s`-instruksjonene og ikke ved å regne i `f64` og runde av til slutt: dobbel avrunding kan gi et annet siste bit enn spesifikasjonen krever. `min`/`max` gjenbruker greinen fra `f64`, med `orps`/`andps` i stedet for `orpd`/`andpd` for å velge riktig nullfortegn.
`copysign` tar fortegn fra andre operand og kodes som bitarbeid for begge bredder: flyttallene leses ut i heltallsregistre, `and` mot størrelsesmasken og signbiten, `or`, og tilbake. Det er billigere og enklere enn å bygge en vektormaske, og det håndterer NaN riktig uten egne sjekker.
Det som fortsatt mangler av tallopkodene er `ceil`, `floor`, `trunc` og `nearest` (både `f32` og `f64`), som krever `frint*` på ARM64 og SSE4.1 `roundss`/`roundsd` på x86-64, pluss `promote`/`demote` og de resterende `f32`-konverteringene.

### D55 – Enkelpresisjons-konvertering og grensen under −2³¹
`f32.convert_i64_s/u` rundet gjennom `f64` og smalnet til slutt, som avrunder to ganger. For verdier over 2⁵³ der `f64`-formen ligger nøyaktig på en `f32`-midt mellom to naboer (for eksempel `0x8000008000000001` = 2⁶³ + 2³⁹ + 1, som i `f64` blir 2⁶³ + 2³⁹), valgte den andre runden den jevne naboen, og svaret ble én enkeltpresisjons-ulp feil.
Begge backends konverterer nå rett til enkel presisjon: `cvtsi2ss` på x86-64 og `scvtf`/`ucvtf` med `S`-register på ARM64. Den usignerte 64-bits varianten har ingen egen instruksjon på x86-64; den halverer med `(x >> 1) | (x & 1)`, konverterer fortegnslikt (`h < 2⁶³`) og dobler med `mulss`. Den droppete biten blir dermed en sticky-bit, som er det som gjør at avrundingen forblir eksakt uten en andre runde. Alternativet – å beholde dobbel vei og rette opp med et halveringsknep i `f64` – ble prøvd og forkastet: det er vanskeligere å begrunne og ga ikke riktig svar for alle tilfeller.
Nedre grense for `i32.trunc_f64_s` var −2³¹, men spesifikasjonen sier at det åpne intervallet mellom −2³¹−1 og −2³¹ fortsatt trunkerer til −2³¹. Grensen er derfor −2³¹−1 og eksklusiv (`JA` etter `ucomisd`, `LT` etter `fcmp`) i begge backends. Samme resonnement gjelder ikke `i64`: der er −2⁶³ nøyaktig representerbar og neste `f64` under er −2⁶³−1024, så det finnes ikke noe åpent intervall å ta feil av.

### D56 – Fuzz av kodegenereringen: to fôr, og én delt x86-kjører
Oppgave 9 krever at vilkårlige validerte moduler gir kjørbar kode og samme svar som tolken. Alternativer: (a) byte-mutere korpusmoduler og sammenligne svar, (b) generere programmer fra en typet stakkmodell, (c) begge.
Målingen avgjorde: (a) alene gir ca. 7 % gyldige mutanter (183 av 2 448; 23 av 612 i første forsøk), fordi en byte-endring nesten alltid ødelegger en LEB-lengde eller en seksjonsramme. (b) alene når koderen hver gang, men lager aldri strukturelle feil. Valget er **(c)**: generatoren er det tette fôret, bytemutantene det brede.
Sammenligningen ser bort fra NaN-payload (begge NaN regnes som like), siden to motorer kan velge ulikt bitmønster uten at svaret er uenige. Moduler med import, `start` eller `memory.grow` hoppes over i mutant-fôret: import og `start` gir ulikt utgangspunkt mellom driverne, og vekst gir ulik minnestørrelse når fuzz-kjøreren ikke gir rom. Vekst er dekket av korpusdriveren (D52, oppgave 8).
x86-kjøreren ligger i `tests/support/aot.rs` med `reserve` som parameter, så korpusdriveren og fuzzeren ikke kan komme i utakt om instansoppsettet (D48). Frøet er fast, og utskriften tar med programmets bytes, så en feil kan spilles av igjen.

### D57 – Hvordan AOT måles mot Rust
Målet er «innen 2x av tilsvarende Rust». Alternativer: (a) måle idiomatisk Rust som kompilatoren får gjøre hva den vil med, (b) låse Rust-siden til scalar arbeid med `black_box`, (c) velge kerner der arbeidet ikke kan omformes.
(a) ble prøvd og ga ugyldige tall: LLVM bretter en sum-løkke til en formel (0 ns), vektoriserer en fyll-og-summér-løkke (33x) og omformer naive `fib`, så sammenligningen sto mot en annen algoritme enn den koden gjør. (b) ble prøvd og var utilstrekkelig: `black_box` på argumentet stoppet ikke formelen, og per-iterasjons-`black_box` ville lagt overhead bare på Rust-siden.
Valget er **(c)**: kernene har en seriell avhengighet (et lineært kongruenssteg) som ingen optimerer bort, så begge sider gjør den samme scalar jobben. Målingen tar én kjøring per måling (ingen løkke å heise arbeid ut av), beste av 20, vekselvis AOT og Rust.
Resultatet er at målet ikke er nådd: rundt 2,6x for `hash` og `memory` og 4,0x for `recursion` (to kjøringer, 2,54–2,66x og 3,99–4,11x). Testen står som gate og skal ikke svekkes; optimaliseringen er oppgave 10b.

### D58 – Lokalverdier holdes i samme register per blokk
`local.get` og `local.set` senkes ikke lenger til en `Copy` hver gang. `Build::local_cur` holder registeret som er gjeldende for hver lokal, en lesing bruker det direkte, og `flush_locals` skriver tilbake til de kanoniske lokalregistrene ved hver blokkgrense, siden det er dem neste blokk leser. Det fjernet tre av elleve IR-instruksjoner i hash-løkka og ga `hash` 2,66 → 2,25x og `memory` 2,66 → 2,35x.
Alternativet – blokkparametre (phi) for lokaler – gir enda mindre kode, men krever at hver gren sender med alle lokaler som er i live, og er en større omskriving av senkingen og av alle kantkopier. Det er utsatt, ikke glemt.
To feller ble funnet av testene: (a) en lesing som fortsatt ligger på stakken når lokalen skrives, må flyttes til en fersk register før den kanoniske kan overskrives (`set_local`); (b) når en lokal får verdien til en annen (`local.get 1; local.set 0`), peker to lokaler på samme kanoniske register, og tilbakeskrivingen skrev over en verdi som fortsatt var i bruk (`flush_locals` kopierer slike verdier først). Uten (b) skrev `collections` ut en tom liste, og 98 tester fanget det.
Å holde konstanter i registre over en løkke ble også prøvd og forkastet: de blir levende fra inngangsblokken til slutten, og med ni allokerbare heltallsregistre spilles løkkas egne verdier i stedet. `hash` gikk fra 2,66x til 3,00x. Konstanter materialiseres derfor fortsatt per bruk, men nå rett i målregisteret.

### D59 – En benchmark-baseline må bevises med disassembling
Første gyldige måling ga `recursion` 3,99–4,11x mot `rust_fib`, og ble rapportert som et reelt tall. `otool -tV` på testbinæret viser at det ikke var det: LLVM skriver om naiv `fib` til en løkke med ett rekursivt kall per iterasjon, og gjør det samme med en sum av to deltrær. Gjesten gjorde alle kallene, Rust gjorde færre, så forholdet målte ikke kodegenerering.
Regelen er derfor: en kjerne er bare gyldig som baseline når disassemblingen viser samme kallstruktur som gjesten. Rekursjonskjernen er en implicit tregang der høyre barns indeks avhenger av venstre resultat (`right = 2i + 1 + (a & 1)`, der `a` er venstre deltre). Ingen slik omskriving kan gjøre det om til en løkke, og disassemblingen viser to `bl` per node, som i gjesten. Med likt kalletre er tallet 7,80x. Det er den ærlige statusen, og den er verre enn den forrige.

## D60 – Instruksjonsvalg: direkte målregister og immediate-bretting
Hash- og minneløkkene brukte 2,25x og 2,35x Rust etter D58, og disassemblingen viser hvorfor: hver binæroperasjon leste operandene inn i skrapregistre, kopierte den ene til et tredje, regnet der og kopierte resultatet til målet, og hver konstant ble materialisert med `movz`/`movk` i sin egen register.
Valg:
- **Direkte målregister.** En heltallsoperasjon skriver i verdens eget register når den har ett, ellers i skrapregisteret som spilllagringen leser. Registerfordeleren gir aldri en kilde og et mål samme register (intervallene overlapper i instruksjonsposisjonen), så kopien var aldri nødvendig.
- **Immediate-bretting.** En konstant i andre operand blir et immediate-felt: 12-bit for `add`/`sub`/`cmp` (med fortegn byttet om, så `a + (-1)` blir `sub #1`), bitmask-immediate for `and`/`or`/`xor` (det finnes ingen annen immediate-form for logiske operasjoner, så kodingen søkes fram blant to `N`-verdier, 64 størrelser og 64 rotasjoner), `lsl` for multiplikasjon med en toerpotens, og `add rd, rn, rn, lsl #k` for en multiplikasjon med 2^k+1.
- **Utelatte konstanter.** En konstant hvis eneste bruk ble brettet inn, sendes ikke ut i det hele tatt. Tabellen over konstanter er nøklet på **antall definisjoner**: en lokal starter som en konstant og skrives deretter om gjennom `Copy`, så startverdien er bare kjent så lenge ingenting annet skriver registeret. Uten den regelen ble `cmp` mot en lokal sammenlignet med dens opprinnelige null, og `tree.varde` rekurserte til vertsstacken tok slutt – ARM64-kjøresuiten fanget det.
Effekt, målt nativt: `hash` 2,25 → 1,25x, `memory` 2,35 → 1,28x, `recursion` 7,80 → 3,51x. x86-64 har ikke fått de samme valgene ennå (se `docs/STUBS.md`).

## D61 – Kallkonvensjon med registerargumenter
Et kall kostet omtrent 20 instruksjoner mot Rusts sju (D43): to per argument for å pushe det, to for å lese det i den kalte funksjonen, stakkjusteringen rundt kallet, og én lagring per callee-saved register i prologen og epilogen.
Valg for ARM64:
- **Argumenter i registre.** Heltall i `x0`–`x5`, flyttall i `d0`–`d5`, talt per klasse. Den sjuende og senere av hver klasse går på stakken i 16-byte spor over rammen, og kalle-siden flytter `sp` bare når den har slike.
- **Resultater i de samme registrene.** Et argument er dødt når kallet har lest det, og den kalte skriver resultatene til slutt, så én registerbank tjener begge veier. Det er også grunnen til at de ikke er allokerbare: en verdi som lever over et kall kan aldri ligge der.
- **Alle allokerbare registre er fortsatt callee-saved**, så registerfordelingen kan se bort fra kall. Prologen lagrer dem i par med `stp`, epilogen henter dem med `ldp`.
- **Stakkgrensen og fellekontrakten er uendret:** prologen sammenligner `sp` med grensen i instansord 2 (felle 5), og hvert kallssted leser fellekoden etter `bl`/`blr`. Ingen sikkerhetssjekk er fjernet for å spare instruksjoner.
- **Driverne eier konteksten.** Testdriveren legger mål, instans og argumentmatrise i én heap-eid matrise og sender pekeren i `x0`. Første forsøk sendte pekerne som heltall i en lokal matrise, og da behandlet optimaliseringen matrisen som død før den genererte koden hadde lest den – det krasjet bare i release.
- **x86-64 bruker fortsatt stakken** for egne kall. Semantikken er den samme (samme resultatregistre, samme fellekontrakt, samme callee-saved-regel), men ABI-en er ikke lik før porten er gjort; det står i `docs/STUBS.md` og i rapporten.
Effekt, målt nativt tre ganger: `recursion` 3,51 → 1,92x, og `hash`/`memory` står på 1,25x og 1,28x.

## D62 – Språkserver uten avhengigheter, med UTF-16-posisjoner
Alternativer: (a) et LSP-rammeverk som `tower-lsp` med `serde_json`, (b) egen JSON og egen protokoll i `varde-cli`, (c) bare en CLI som editoren kaller.
Valg: **(b)**. Prosjektet har ingen tredjepartsavhengigheter utenom testkorpuset, og en språkserver trenger bare en liten del av LSP: `initialize`, `shutdown`, `exit`, `didOpen`/`didChange`/`didClose`, `publishDiagnostics`, `completion` og `definition`. JSON-leseren ligger i `crates/varde-cli/src/json.rs` (med `\uXXXX`, surrogate-par og dybdegrense), rammene i `lsp.rs`. Posisjoner regnes i UTF-16-kodeenheter fordi protokollen krever det: `æøå` er én enhet, emoji to. Dokumenter synkroniseres fullt (`change: 1`), som er enkelt og riktig for filer av denne størrelsen.
Fullføring og definisjon leses fra syntakstreet, ikke fra typesjekkeren: det virker også mens filen har feil. Feilene kommer fra `varde_cli::check`, altså nøyaktig samme sjekk som `varde check`. Svakhet: ingen omdøping, hover eller semantiske tokens, og medlemmer etter `.` filtreres ikke på type.

## D63 – `.tindrapp` som egen container, og en låsefil med fingeravtrykk
Alternativer for pakken: (a) ZIP eller tar, (b) en WASM custom section med manifestet, (c) egen container.
Valg: **(c)**, `VARDEPKG`, én formatbyte, manifestlengde som fire byte liten-ende, manifestet som UTF-8 JSON og så modulen. (a) krever kompresjons- og arkivkode vi ikke trenger. (b) gjør manifestet usynlig for alt som bare leser modulen, og en re-encoding av modulen kan miste det.
Manifestet bygges fra `uses`-linjene i kilderekkefølge og gir håndtallene kontrakten krever: logg 1, vindu 2 for en app, så 3, 4, …; en tjeneste starter på 2. `restart` tas med som kildetekst, siden Tindr bare skal lese policyen, ikke regne den ut.
`varde.lock` har kontraktsversjon, kildens filnavn og FNV-1a-64-fingeravtrykk av kilde, manifest og modul. Det er ikke kryptografi, men nok til å se om en inndata har endret seg, og det krever ingen avhengighet. Låsefilen har foreløpig ingen avhengighetsgraf: `varde pkg` pakker én fil, fordi `import` fra en annen pakke ikke er kompilert ennå. Feltet er reservert for det (se `docs/STUBS.md`).

## D64 – Hot reload ved å flytte heapen og kalle `render`
Alternativer: (a) spill av hendelsesloggen på nytt mot den nye koden, (b) kopier hele minnet fra den gamle instansen, (c) krev lik datalayout og kopier bare heapen og de globale verdiene.
(a) ville gjentatt sideeffekter som logging og filskriving, og krever at alle hendelser er reversible. (b) overskriver den nye modulens data-segmenter, så nye tekststrenger ville ikke slå gjennom. Valget er **(c)**: apper eksporterer `render`, som tegner treet på nytt fra tilstanden uten å initialisere den (kontrakt 0.6). `App::reload` laster den nye modulen, krever at data-segmentene slutter på samme offset, at antallet globale verdier er likt og at minnet har samme størrelse, kopierer så minnet fra data-slutten og utover og alle globale verdier, og kaller `render`. Ventende vertsoperasjoner avviser byttet, fordi lukningene deres hører til den gamle koden.
Prisen er at en endring som flytter data-segmentene (for eksempel en lengre tekststreng) må starte appen på nytt. Det er ærligere enn å kopiere heapen til et annet sted og håpe at ingen peker ble feil. Gamle closure-blokker kan også inneholde funksjonsindekser fra den gamle modulen; bare tilstand som ikke er en closure, er garantert trygg. Begge grensene står i `docs/STUBS.md`.

Etter herdingen (v8.1) krever reload også at funksjonsantallet og tabellengden er like, fordi en closure-blokk lagrer en tabellindeks. `render` lager en ny callback-tabell, så vertshendelser ikke treffer gamle behandlere. En stabil closure-ID som tåler at to funksjoner med samme signatur bytter plass finnes ikke ennå; det står i `docs/STUBS.md`.

## D65 – Pakker: én fil nå, avhengighetsgraf i V9
Alternativer: (a) innfør pakkesyntaks og avhengighetsgraf nå, (b) utsett alt til V9, (c) behold én fil, men gjør låsefilen kontrollerbar og containeren streng.
Valg: **(c)**. `import` fra en annen pakke er ikke kompilert ennå (typesjekken stopper det), så en graf ville vært pyntet. Det som kan bevises nå: `varde pkg --check` bygger pakken på nytt og sammenligner `varde.lock` byte for byte (kilden, manifestet og modulen), og `unpack` avviser en container uten WASM-modul. Format 1 er uendret, så eksisterende `.tindrapp`-filer leses som før.
Modellen for V9: en pakke er én kildefil med én eller flere enheter; en avhengighet er en annen `.tindrapp` med navn, kontraktsversjon og fingeravtrykk; låsefilen får en sortert liste med `navn`, `contract` og `fingerprint`, og oppløsningen skjer fra `import`-stiene når de kompileres. Da er en reproduserbar bygging «samme låsefil, samme moduler», ikke «samme mappe på samme maskin».

## D66 – x86-64-kallkonvensjonen blir stående i V8-herdingen
Alternativer: (a) porter ARM64-konvensjonen (argumenter i registre, resten på stakken) nå, (b) la stakken være og skriv en plan, (c) bytt til plattformens ABI.
Valg: **(b)**. x86-64-koden kan ikke kjøres nativt på denne maskinen (D41), så en endring kan bare måles i emulatoren; å bytte kallkonvensjon uten et ekte tall ville vært å gjette. Kostnaden er dokumentert: hvert kall legger alle argumentene på stakken og prologen sparer alle allokerbare registre (V7-rapporten), mens ARM64 holder de seks første i registre. Planen: (1) mål `hash`, `memory` og `recursion` i emulatoren med dagens kode som baseline, (2) flytt de seks første argumentene til `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9` og resten til stakken, (3) la callee-saved-registrene være som i dag, (4) sammenlign mot tolken i `emu`-testene og mot Rust i benchmarken, (5) krev at 2x-gaten fortsatt er grønn på ARM64 og at x86-64-tallene forbedres. Ingen av stegene endrer gaten; den ligger i `crates/varde-aot/tests/bench.rs`.

## D67 – Closure-identitet: fingeravtrykk per tabellplass, ikke posisjon alene
Alternativer: (A) en stabil closure-ID uavhengig av tabellposisjon, (B) en kompatibilitetskontroll som sammenligner identitet og plassering, (C) migrering som skriver om `HEADER` i bevarte closure-blokker, (D) avvis reload når kompatibilitet ikke kan bevises, eller en kombinasjon.
Valg: **B + D**. Hver tabellplass får et fingeravtrykk av fangstoppsettet (`layout`) og av koden (`code`), pluss et `transient`-flagg for closures som ble bygget inne i en `vis`-blokk. Metadata ligger i custom-seksjonen `varde.closures`, 24 byte per plass. `App::reload` krever at hver plass som var en ikke-transient closure har samme fingeravtrykk i den nye modulen; ellers avvises byttet. Transiente behandlere hoppes over fordi `render` lager nye.
(A) alene er ikke nok: en closure-blokk har ett headerord, som må være tabellindeksen for at `call_indirect` skal virke, og en ID kan ikke avgjøre om en redigert kropp er samme closure. (C) krever å finne closure-blokkene i en utypet heap uten allokeringsliste eller tag, altså en endring av minnelayouten med høy risiko, og den løser ikke hvilken ny plass en redigert closure skal peke på. (D) alene ville tatt bort V8.1-evnen til å beholde closures ved reload.
Følge: en endret closure-kropp i tilstand gir avslag og krever omstart, mens tekstendringer, layoutendringer utenfor closures, endrede hendelsesbehandlere og alle reloads uten closures virker. Fingeravtrykket er bundet til kompilatorversjonen, som er greit fordi sammenligningen skjer mellom to moduler fra samme kjørende kompilator. `transient` bygger på at `vis` ikke kan endre tilstand; en closure som lagres indirekte gjennom et funksjonskall er ikke dekket (se `docs/STUBS.md`).
Første forsøk la tabellen i et data-segment. Det ble forkastet: heapstarten fastsettes under loweringen, før tabellen finnes, så tabellen havnet inne i heapen og ble overskrevet av første `alloc`. En custom section er build-metadata og kan ikke overskrives.

## D103 – Arena-regler for `(x)`-mønsteret og hodet til en closure
To steder i Rust-parseren kaster en verdi som allerede er bygd. I arenaen ligger nodene da allerede inne, så regel 2 i planens §4.2 («en node opprettes der Rust bygger verdien») trenger en presisering.
- **`(x)` som mønster.** Rust leser `(x)` som en liste med ett mønster og flytter `kind` ut av det (`items.remove(0).kind`); innpakningen med det indre spennet kastes, og `pattern` lager et nytt mønster med det ytre spennet. Alternativer: (a) fjerne den indre noden (den er alltid den siste som ble lagt til) og la `pattern` legge til samme `kind` med det ytre spennet; (b) beholde noden og endre spennet; (c) beholde begge. Valg: **(a)**. Det gir nøyaktig Rusts tre og samme id-rekkefølge som en ny node. (b) lager noden et annet sted enn Rust bygger verdien. (c) gir en foreldreløs node (I3).
- **Hodet til en closure.** `closure_head` kan bygge typer (`(x: Int) -> T`) og så finne ut at det ikke var et hode; Rust kaster da resultatet, også en feil, og leser fra `{` på nytt. Varde tar `mark` før hodet og ruller tilbake til den (§5.6) når hodet ikke brukes. Dette er ikke en gjenopprettingsgrense (P1–P3), men samme mekanisme.
- **`is_keyword_hint`** sjekker koden (E0122 eller E0123) i stedet for meldingsteksten. Det er de eneste to meldingene som begynner med «unknown word» eller inneholder «is a Norwegian keyword» i katalogen.

## D132 – Foldet NaN er alltid den kanoniske stille NaN, også i Rust (V10.5.7)
`cargo test --workspace` feilet på x86-64 Linux i `varde_optimizer_matches_rust_on_modules`: fire av 1 200 genererte moduler hadde `f64.const 0x7ff8000000000000` i Varde og `0xfff8000000000000` i Rust. Årsaken er at Rust-folderen (`opt.rs`) regner `0.0 / 0.0` på maskinen den kjører på. x86 (SSE) gir NaN med fortegnsbit satt, ARM gir `0x7ff8…`. Utviklingsmaskinen var ARM, så testen var grønn der. D122 forutså nettopp dette («avgjøres der»).
Alternativer: (a) la testen regne alle NaN som like. Det svekker en test og skjuler at modulen avhenger av byggemaskinen. (b) la Varde-folderen etterligne x86. Gir samme problem på ARM. (c) la begge gi den kanoniske stille NaN `0x7ff8000000000000` for resultatet av `+ − × ÷`.
Valg: **(c)**. WASM sier ikke hvilke NaN-bit en regneoperasjon gir, så ingen program kan stole på dem, og det er et mål at samme kilde gir samme byte på alle maskiner (stage2 = stage3 i V10.7 må kunne bevises på begge arkitekturer). `-x` av en NaN endres ikke (fortegnsbiten snus, som i begge folderne). Varde-porten (`compiler/opt.varde`, `float_result`) gjorde dette fra før, så bare Rust endres: `canonical_nan` i `opt.rs`, med enhetstest. På ARM er resultatet uendret, så ingen tidligere utdata endres.
Merk: antall tester på x86-64 er lavere enn på ARM (597 passed / 88 ignored her mot 612 / 96 i journalen fra 5.6 på Mac), fordi `crates/varde-aot/tests/jit.rs` har en modul `arm64` som bare kompileres på aarch64. Ingen test er fjernet.

## D131 – Hele kjeden i Varde: feilteksten, enheten utenfor `compiler/` og standardbiblioteket som tekst (V10.5.7)
Fire valg i 5.7.
1. **Feilteksten i ABI-en.** Status 1 gir én linje per feil: `linje:kolonne: error[KODE]: melding`, engelsk, kolonne i tegn fra 1. Det er Rusts `Diagnostic::render` med koden lagt til. Alternativer: (a) Rusts `report` (kildelinje med markør, forslag, norsk), (b) en tekst bare for testen. Valg: **linjeformatet**. Testen sammenligner det mot Rust for 604 avviste kilder (alle feilfilene), så posisjon, kode, melding og rekkefølge er bevist. `report` er mer å portere (tegnvinduet, markøren og forslagsteksten) og ingen tester trenger det ennå; det står i `docs/STUBS.md`.
2. **Enheten ligger i `selfhost/unit.varde`, ikke i `compiler/`.** Typesjekken tillater én inngang per program (`fn main`, `app` eller `kompilator`). Alle testprogrammer som kjører koden i `compiler/` har en egen `main`, så en enhet i `compiler/` ville gitt «a program has one entry». Enheten er fire linjer som kaller `compile_source`. En bootstrap bygger pakken `compiler/*.varde` + `selfhost/unit.varde` med `--unit VardeKompilator` (testen gjør det i en midlertidig mappe).
3. **Standardbiblioteket som tekst.** Enheten har ingen filer å lese `std/*.varde` fra, så `compiler/std_source.varde` har dem som én tekst. Filen er skrevet av testen `std_source_is_in_sync`, som feiler med kommandoen for å skrive den på nytt når `std/` endres. Alternativ: lese filene ved bygging (krever en ny innebygd) eller et eget byggesteg; avvist fordi en generert, innsjekket fil og en vakttest er det minste som virker.
4. **Den gamle signaturen `-> [UInt8]` beholdes.** Planen ba 5.7 avgjøre om den fjernes. Å fjerne den ville slettet testene som dekker den (`compiler_unit.rs`) uten at noe annet vinnes; V9-ABI-en og verten er uendret. Den tas opp igjen i V10.7, når stage1 bare bruker `Kompileringsresultat`.

## D130 – Sammenslåing på stedet i spenntabellen, fordi runtimen ikke gjenbruker store blokker (V10.5.5)
Selvsjekken (`varde_checker_checks_the_compiler_itself`) falt med «trap: unreachable» da `compiler/` vokste fra 25 347 til 27 503 linjer. Årsaken ble funnet med kallstakken ved fellen: `rt_alloc` fikk ikke mer minne, og minnet sto på 65 536 sider (4 GiB). Runtimen (`varde-ir/src/rt.rs`, `SMALL = 512`) har frilister bare for blokker opp til 512 byte; en frigitt blokk over det blir aldri brukt igjen. `SpanTable.flush` bygde fire nye store lister ved hver sammenslåing (ca. 1 200 ganger), og de gamle ble liggende som dødt minne.
Alternativer:
- (a) endre runtimen slik at store blokker gjenbrukes (størrelsesklasser som er toerpotenser). Riktig på sikt, men det endrer IR-en til alle program, må gjøres likt i Rust-runtimen og i Varde-porten fra V10.5.2, og røres ikke midt i V10.5.
- (b) slå sammen på stedet fra baksiden. Lista vokser med amortisert fordobling, så det døde minnet er under det dobbelte av sluttstørrelsen, og ingenting i runtimen endres.
- (c) øke minnegrensen. Umulig: 4 GiB er grensen i wasm32.
Valg: **(b)**. Innhold og rekkefølge er uendret, så ingen dump endret seg. Selvsjekken går igjen (116 s alene).
Åpen risiko: samme mønster (store lister som bygges på nytt ofte) andre steder kan gi samme feil når kompilatoren selv kjører som WASM i V10.7. Da må (a) gjøres. Ført i `docs/STUBS.md`.

## D129 – Laveringen i Varde: arena-nøkler, `unported` og hva testen sammenligner (V10.5.3)
Porten av `lower.rs` er den største delen av V10 (omtrent 7 000 linjer), så den tas i tre steg (5.3, 5.4, 5.5). Fem valg ved første steg.
- **Syntakstreet.** Rust bruker `&'a Expr`; Varde har arenaer (D86). Hvert uttrykk leses i treet til filen som lavereres (`Fx.file`; 0 er biblioteket, 1 brukeren), og der Rust bruker adressen til et uttrykk som nøkkel (`pre`, D115) blir nøkkelen paret (fil, node) som ett tall (`pre_key`). Alternativ: kopiere uttrykk inn i én arena; avvist, fordi en konstants verdi og en parameterstandard ligger i en annen fil enn funksjonen (`foreign`).
- **Tabeller.** `HashMap` blir sorterte tabeller (D124): `NameTable` for tekstnøkler, `SpanInts` for typefunksjoner, og en generisk substitusjon er en `Subst` (parallelle lister). Nøkkelen til en instans er `"id:param=type,...:self"` med parene sortert, slik Rusts `InstanceKey::sort`.
- **`unported`.** Det som ikke er porten ennå (data i 5.4, lister, closures, protokoller og feil i 5.5) kaller `unported`, som feiler med meldingen «not ported yet: …». Alternativ: bruke E0294 (`not_yet`) som Rust. Valg: **egen melding**, fordi E0294 er et ekte svar som Rust også gir (43 steder), og testen må kunne skille «ikke porten» fra «Rust gir også feil». Testen teller en kilde som `UNPORTED` som hoppet over, aldri som lik, og hver test har et minimum for hvor mange som sammenlignes (`core`: alle 24; `tests/run`: minst 14 av 49; generert: minst 140 av 240). Minimumet i `tests/run` stiger til 49 i 5.5, og da fjernes `unported`.
- **V10.6.** `is_async_fn` svarer som Rust, men `async_function` og alle `await`-kroker er tomme eller `unported` (D125). `app`, `tjeneste` og `kompilator`-enheten gir `unported` i `lower_unit`.
- **Optimalisereren.** `lower_unit` tar `optimize` og ignorerer den til 5.6; testene i 5.3 sammenligner derfor bare mot `compile_module(src, false)`.
Navn: `lower.varde` (typer, hjelpere, `Fx`), `lower_fn.varde` (funksjoner, blokker, setninger), `lower_expr.varde` (uttrykk, tekst, enkle operatorer), `lower_call.varde` (binære operatorer, `if`, kall), `lower_builtin.varde` (innebygde funksjoner, tilordning, `for`), `lower_unit.varde` (inngang og `pick_target`) og `lower_stubs.varde` (det som kommer i 5.4 og 5.5). Alle bruker `extend Lowerer`.

## D128 – `FuncBuilder` og lukninger i runtime-porten (V10.5.2)
D127 flyttet `builder.rs` til 5.3. Runtime-hjelperne (5.2) bygges med den, så den kom i 5.2.
Rusts `FuncBuilder` tar lukninger som får byggeren som parameter (`b.if_(|b| ...)`). Alternativer: (a) beholde lukningene og la dem fange byggeren (`b.if_({ ... })`), siden en klasse er delt; (b) bytte til par av kall (`begin_if` / `end_if`); (c) en egen byggerhjelp uten lukninger.
Valg: **(a)**. Koden får samme form som Rust, så porten kan gå linje for linje og et skript kan oversette det meste (D112). Stage0 tar lukninger som fanger en klasse uten problem, og IR-dumpen er lik Rust.
Etiketter er `Int` (absolutt dybde), flyttallskonstanter skrives som 16 heksiffer (`b.f64("4024000000000000")`, oversatt fra `10.0` av oversetteren), og Rusts `Some`/`None` i `for`-løkker er byttet med en vakt (`-1` for «ingen lokal»). `weak` er et nøkkelord i Varde, så lokale med det navnet heter `wk`.

## D127 – IR-en i Varde: navn, flyttallsbit og når `builder.rs` kommer (V10.5.1)
Tre valg ved porten av `ir.rs` og `varde-wasmgen`.
- **Navn.** `Import` finnes allerede i syntakstreet (`compiler/ast.varde`), og Varde har én felles navnerom. Alternativer: (a) `IrImport`, `IrFunc`, `IrGlobal`, `IrModule`; (b) bare `IrImport` og la resten stå; (c) flytte syntakstreets navn. Valg: **(a)**, så alle IR-strukturene har samme prefiks. Rusts `Func` og `Module` har ingen kollisjon nå, men `Module` vil få en i V10.6 (enheter).
- **Flyttallskonstant.** `Instr::f64Const` holder bitene (`UInt64`), ikke en `Float` (D122), og `-0.0` og NaN-nyttelast blir derfor eksakte uten flyttallsregning. Optimaliseringen i 5.7 regner bitene om til `Float` og tilbake med `float_bits`.
- **Fingeravtrykk.** FNV-1a 64 holdes som bitene i en `Int`, og produktet går gjennom `omsluttGange`; `u64_bits` og `bits_u64` gjør om til `UInt64` der tallet skal lagres eller sammenlignes. Alternativ: regne alt i `UInt64`; avvist fordi stage0 sjekker overflyt der.
- **`builder.rs` (`FuncBuilder`) flyttes til 5.3.** Planen la den i 5.1, men den brukes først av laveringen, og dens test (at laveringen gir samme IR-dump) finnes først da. 5.1 leverer typene, dumpen, leseren og koderen, som er det testene i 5.1 trenger.
- **Leseren** (`ir_read`) finnes bare for testene (D126). Den stopper ved første feil og gir en melding med linjenummer i `IrReader.error`; Varde har ikke noe panikkvern.

## D126 – Inndata til koderen i testene: IR-dumpen leses av Varde (V10.5.0)
Koderen (5.1) må testes alene, før laveringen finnes. Den trenger IR-moduler som inndata, og de må være de samme på begge sider.
Alternativer: (a) Rust lager modulene (tilfeldige og fra korpuset), skriver dem som IR-dump, og Varde leser dumpen tilbake til en modul, koder den og sammenlignes med `varde_wasmgen::emit` på Rust-modulen; (b) en generator for tilfeldige moduler i både Rust og Varde fra samme frø; (c) en leser i Rust som gjør dumpen om til noe Varde kan bruke på en annen måte.
Valg: **(a)**. Det er bare én generator, så ingen forskjell mellom to generatorer kan se ut som en feil i koderen. Dumpen får en leser (`ir_read` i `compiler/ir_dump.varde`, bare for testene), og `dump → les → dump` må gi samme tekst, så dumpformatet er testet for seg. De samme modulene fra Rust-laveringen av korpuset brukes når 5.3 og utover gir ekte moduler. (b) dupliserer arbeid og kan gi to ulike generatorer; (c) flytter problemet uten å løse det. Dumpen er IR-ens tekstform, ikke WASM; den skrives av `tests/support/ir_dump.rs` og er kontrakten mellom Rust og Varde i hele V10.5 (som `type_dump.rs` var i V10.4, D116).

## D125 – Hvilke deler av laveringen som er V10.5, og hva V10.6-krokene gjør (V10.5.0)
Planen sier at app, tjenester, async og meldingsformatet er V10.6. Men `lower.rs` kaller syv funksjoner i de filene: `pick_target` (velger `main`, `app` eller `tjeneste`), `is_async_fn`, `awaits_in_block`, `awaits_in_expr`, `cond_tests_rewind`, `rewind_guard_start` og `rewind_guard_end`. En måling av hvilke funksjoner som kjøres for hver kilde i korpuset (295 kilder: 49 i `tests/run`, 22 eksempler, 114 i `tests/check/ok` og 110 i `tests/parse/ok`, midlertidig telling som er fjernet igjen) viste:
- Alle 49 `tests/run` og 15 av 22 eksempler (`02_hei` til `12_klasser`, `19`–`22`) bruker bare disse sju, og bare i en funksjon uten `async`. Da er `async_ctx` tom, og de gjør ingenting: `awaits_in_*` gir `None`, vaktene skriver ingen instruksjoner, og `cond_tests_rewind` er det samme som `cond_tests`.
- Fire eksempler er enheter (`01_teller`, `13_capabilities`, `16_tjeneste`, `17_komponenter`) og trenger resten av V10.6. Tre gir feil i Rust: `14_async` (E0203, ingen `main`), `15_blokkering` (E0295, flere enheter) og `18_moduler` (E1023, trenger en pakke).
- Av `tests/check/ok` (114) har 102 ingen `main` (E0203), og av `tests/parse/ok` (110) gir 104 en feil. Resten er gyldige.

Alternativer: (a) port de sju som tomme kroker i V10.5 og fyll dem i V10.6; (b) port hele `lower_async.rs` nå; (c) la V10.5 hoppe over `async` med en egen kodevei.
Valg: **(a)**. Krokene har samme navn og signatur som i Rust, og `async_ctx` er alltid tom i V10.5, så kroppene er de som Rust kjører for en vanlig funksjon, ikke stubber som skjuler et hull. En kilde som trenger mer (en `async fn`, `await`, `app`, `tjeneste` eller `spawn`) gir E0294 slik Rust gjør når koden ikke finnes, og `pick_target` støtter `main` og `kompilator` til V10.6. Det er listet i `docs/STUBS.md` med V10.6 som frist. Differensialtesten tar også med kilder som Rust avviser eller som trenger V10.6, og krever at Varde gir *samme feil på samme sted* der Varde ikke kan lage koden ennå. Kildene i korpuset som er enheter (`01`, `13`, `16`, `17` og de i `tests/check/ok` med `app` eller `tjeneste`) blir prøvd i V10.6, ikke i V10.5.

## D124 – Rekkefølgen i laveringen kommer ikke fra hashtabeller (V10.5.0)
Rust-laveringen bruker `HashMap` og `HashSet` mange steder (`instances`, `strings`, `type_fns`, `text_fns`, `cmp_fns`, `eq_fns`, `dispatch`, `conform_fns` med flere i `lower.rs`, og `uses` og `loop_end` i `opt.rs`). Hashrekkefølgen i Rust er tilfeldig, så hvis utdata avhang av den, ville Rust-modulen ikke vært lik fra kjøring til kjøring, og en test mot Rust ville vært umulig. Gjennomgang av hver bruk:
- **Bare oppslag** (`get`, `insert`, `contains`): `instances`, `pre`, `strings`, `type_fns`, `text_fns`, `cmp_fns`, `eq_fns`, `handle_drops`, `enc_fns`, `dec_fns`, `msg_calls`, `overrides`, `cells`, `borrowed`.
- **Gjennomgått, men sortert først:** nøkkelen til en instans (`subst` sorteres, lower.rs 788), `dispatch` (6260) og `conform_fns` (6327) sorteres før bruk, og navnene i en closure sorteres før de fanges (5855).
- **`opt.rs`:** `coalesce_locals` går gjennom `uses`, men legger intervallene i en liste som sorteres (`intervals.sort()`) før noe tildeles; `inline` bruker `uses` og `small` bare til oppslag.
Funn: ingen utdata hviler på hashrekkefølge. Varde-portene bruker derfor de samme sorterte listene der Rust sorterer, og sorterte tabeller med binærsøk (D110) til oppslag. Hvis 5.3–5.6 finner en bruk som ikke er sortert, skal Rust rettes først (sortert, med egen test), ikke Varde gjøres lik tilfeldigheten.

## D123 – Formen på IR-en i Varde: rekursiv enum, som i Rust (V10.5.0)
Arkitekturdokumentet (§4.7) foreslo en arena med blokker og id-er. Planen (§3) lot valget stå åpent til proben var målt.
Alternativer: (a) rekursiv `enum Instr` med lister i casene (`block(BlockType, [Instr])`, `hvis(BlockType, [Instr], [Instr])`), som i Rust; (b) arena med blokk-id-er og absolutte hopp.
Måling (`ir_tree`, `stage0_ir_builder_cost_is_linear`, `stage0_byte_output_cost_is_linear`): en rekursiv enum bygd med en stakk av åpne blokker i en klasse (som Rusts `FuncBuilder`) går gjennom stage0 uten kopiering. Kostnaden er 4 739 instruksjoner per gruppe ved 1 000 og 4 756 ved 20 000 (forhold 1,00), og en gjennomgang 2 000 nivåer dypt går uten problem. Byte i en liste i en klasse koster 380 instruksjoner per byte ved 10 000 og 344 ved 1 000 000 (forhold 0,91).
Valg: **(a)**. Den har samme form som Rust, så porten kan gå funksjon for funksjon (D112), og IR-dumpen og fingeravtrykket (D68) blir like uten oversettelse. (b) ville gjort hver funksjon i `lower.rs` og `opt.rs` til noe annet enn Rust-funksjonen den porterer, uten at målingen viser noen gevinst. Hopp bruker relativ dybde som i Rust (`Br(n)`).

## D122 – Flyttall som byte: heltall og flyttallsregning, ingen ny innebygd (V10.5.0)
WASM lagrer `f64.const` som 8 byte etter IEEE 754, og optimaliseringen regner ut flyttall på forhånd (`opt.rs`: `+ − × ÷`, sammenligning, heltall til flyttall). Varde har ingen måte å lese bitene i en `Float` på.
Alternativer: (a) nye innebygde `Float.biter` og `Float(biter:)` (endring i stage0 og prelude, rett til `i64.reinterpret_f64`); (b) regne bitene ut i Varde med flyttalls- og heltallsregning; (c) bare kodingen av tall som `numbers.varde` alt gir som bit (literaler), og la folding av flyttall vente.
Måling (`float_bits`, `stage0_float_bits`): (b) virker og er nøyaktig. Skalering med 2 er eksakt i `f64`, så `bits_of` finner eksponent og mantisse ved å dele eller gange med 2 til tallet er mellom 2^52 og 2^53, og `float_of` går motsatt vei. Begge retningene er like Pythons `struct` på 22 verdier, blant dem 0, −0, 0,1 + 0,2, den største verdien, de minste normale og subnormale tallene, ±∞, NaN (skrevet som den kanoniske stille NaN), 2^53 + 1 og avrunding gjennom `Float32`, og `Int.somFloat` gir samme bit som Rust for 2^53 + 1 og −2^63. Kostnaden er opptil ca. 1 100 løkkeiterasjoner for et tall nær null, som er lite til å være en konstant per `f64.const`.
Valg: **(b)**. Det endrer ikke stage0 eller språket, og (a) hadde krevd en ABI-endring i prelude uten at noen annen del av Varde trenger den. Kjent svakhet: NaN-bitene fra regning (for eksempel `0.0 / 0.0` regnet ut i Rust) kan ha en annen payload enn den kanoniske. Rust-folderen produserer den NaN-en maskinen gir; hvis 5.6 finner at et korpusprogram folder til en annen payload, avgjøres det der (D-nummer senere), og NaN skrives som i Rust i testen.

## D121 – Typefuzzen og bombene ved grensen (V10.4.8)
Planen krever minst 2 000 mutanter av korpuset som parser uten feil, med typeendringer (bytt navn, bytt literal, fjern et argument), og bomber med høyde 1 000 og dybde 100. Tre ting måtte avgjøres.
**1. Hvor mutantene lages.** Alternativer: (a) i Varde, i `compiler/fuzz.varde` ved siden av parserens mutanter (V10.3.8), skrevet ut som heks før sjekken; (b) i Rust-testen; (c) bare parserens mutanter.
Valg: **(a)**. Samme mønster som parserfuzzen: generatoren er testkode i Varde, frøet og mutanten skrives ut før sjekken, så en trap viser hvilken mutant det var. `fuzz_type_mutant` gjør én eller to endringer: gi et navn et annet navn fra samme fil eller et ukjent navn (3/9), bytt en literal mot en annen, også grenseverdier som `128`, `32768` og `4294967296` (2/9), fjern første argument etter en `(` (2/9), bytt et innebygd typenavn (`Int16`, `UInt32`, `Float32` …) mot et annet (1/9), eller en av parserens endringer (1/9). Grenseverdiene og typebyttet kom til i V10.4.9, etter at den andre sensoren viste at feil i grensene for tallitteraler slapp gjennom (journalen, V10.4.9). (c) gir nesten bare parsefeil, som parserfuzzen alt dekker.
**2. Hva som telles.** Omtrent en tredjedel av mutantene parser ikke, nesten alle fra parserens endringer. Driveren hopper over dem (`SKIP`), og testen krever at Rust også finner parsefeil i hver av dem. Minstetallet (2 000) gjelder mutanter som faktisk sjekkes: 8 deler med 500 frø, og hver del må sjekke minst 250. Et utvalg på 200 frø går i `just check`.
**3. Hva «høyde 1 000 og dybde 100» betyr.** Parseren stopper ved 100 nivåer og 1 000 ledd, og en funksjonskropp, blokken i en closure og `?? 0` teller med. Alternativer: (a) bruk nøyaktig 100 og 1 000 og godta parsefeil, (b) lag hver bombe i den største størrelsen som parser, der én mer ikke gjør det.
Valg: **(b)**. Sjekken skal få de største trærne parseren slipper gjennom, og testen beviser at de er ved grensen. Funnet (samme i Rust og Varde, ikke en feil i sjekken): noen former når grensen tidlig, fordi hvert ledd bruker flere nivåer: `Int????????` (8), `a ?? a ?? …` (99) og nøstede strenginterpolasjoner (31).

## D120 – Spenntabellen får en sortert sidebuffer (V10.4.7, unntaket for tidsbudsjettet)
Funn: `varde_checker_checks_the_compiler_itself` gikk tom for drivstoff (10^11 instruksjoner). Tabellen over uttrykkstyper (`SpanTable`, D110) er en sortert liste, og hver innsetting flytter alle oppføringene bak den nye nøkkelen. D110 antok at nøklene kommer nesten i rekkefølge. Det stemmer inne i én kropp, men kroppene sjekkes i id-rekkefølge, og metoder får id etter alle toppnivådeklarasjoner. Da havner nøklene langt fra slutten, og innsettingen blir kvadratisk. Målt med tellere (fjernet etterpå): 41 846 633 flyttinger for 13 742 oppføringer. Den første halvdelen av kompilatoren (5 686 linjer) tok 197 s alene. Internering av typer (ca. 23 000 flyttinger) og de andre tellerne var små.
Alternativer:
- (a) Sjekke kroppene i spennrekkefølge. Det endrer rekkefølgen på feilene og id-ene, og da er Varde ikke lenger lik Rust (D112).
- (b) Heve drivstoffet og tidsgrensen. Testen tar da mange minutter, og den kvadratiske kostnaden vokser med kompilatoren.
- (c) En sortert sidebuffer på høyst 256 oppføringer. Nye nøkler settes inn i bufferen, som slås sammen med hovedlista når den er full, eller når noen spør etter lengden eller går gjennom tabellen (`len()` slår sammen først). Oppslag ser i begge.
- (d) En hashtabell i Varde. Det er fartsarbeid etter V10 (D102), og rekkefølgen ville måttet sorteres til slutt likevel.

Valg: **(c)**. Det er en liten, avgrenset retting (ca. 80 linjer i `compiler/table.varde`). Innholdet og rekkefølgen i tabellen er de samme som før, så ingen dump endres. En innsetting koster nå høyst 256 flyttinger pluss en sammenslåing per 256 innsettinger. Det er en fartsretting som D102 og D98 tillater, fordi testen ellers ikke kunne holde budsjettet. Etterpå tok hele selvsjekken (22 filer, 14 392 linjer, 35 789 typer) 65 s. `table_is_deterministic` (begge innsettingsrekkefølgene like Rusts ordnede kart) dekker bufferen, og fire bevisste feil i bufferen fanges (journalen, V10.4.7).

## D119 – De nye negative filene (§6) lages i V10.4.6; vaktene står i 4.7 (V10.4.6)
Planens §6 krever minst 60 nye feilfiler i `tests/check/err/` (`e_<kategori>_<navn>.varde`, med minstetall per kategori), men sier ikke i hvilket delsteg. Vakttestene for dem (`negative_type_files_meet_the_category_minimums`, `type_error_sites_are_covered`) står i akseptansen for 4.7. Alternativer:
- (a) Lag filene i 4.6, som er «Feilsiden: dekning»; `varde_checker_matches_rust_on_check_err` sammenligner dem med Rust med en gang. Vaktene kommer i 4.7, som planlagt.
- (b) Lag både filene og vaktene i 4.7. Da blir 4.6-testen bare de 206 gamle filene, og en prøvekjøring viste at de alt er like.
- (c) Lag filene og vaktene i 4.6. Det flytter akseptansetester mellom delsteg uten grunn.

Valg: **(a)**. Feilsiden er stedet for nye feilfiler, og 4.6-testen blir da noe mer enn en bekreftelse av det prøvekjøringen viste. Hver ny fil skrives med en tiltenkt feilkode; et skript kjører Rust-sjekken, krever at første feil har den koden, og skriver `// error:` og `// at:` fra den. Filene i `follow` skal gi nøyaktig én feil. Planens akseptanseliste endres ikke.

## D118 – Hele sjekken porteres i V10.4.5; 4.6 blir feilsiden (V10.4.5)
Akseptansen for 4.5 er `varde_checker_matches_rust_on_check_ok`: alle filene i `tests/check/ok` skal gi samme dump som Rust. Men planen la `exhaust.rs` og resten av `check.rs` i 4.6, og mange `check/ok`-filer trenger dem: `match` bruker `exhaust` (manglende tilfeller), og feltstartverdier, konstanter, `vis`-blokker og `restart` sjekkes av `initialisers` og typedelen av `bodies` i `check.rs`. Alternativer:
- (a) Port alt som gjenstår av sjekken i 4.5: resten av `expr.rs`, hele `exhaust.rs` og resten av `check.rs` (`check_program`). 4.5-testen tar da hele `check/ok` uten filter. 4.6 blir feilsiden: hele `check/err`, testene for fil uten håndtak og blokkering i UI, og rettingene de fører til.
- (b) Port `expr.rs`, `exhaust.rs`, `initialisers` og visningene i 4.5, og bare feilstiene i `check.rs` (`sendable`, `requirements`, `entries`, sykluser, `uses`) i 4.6. Da trengs tomme stubber for feilstiene i 4.5, og en stubb som ikke sier fra, kan skjule et avvik.
- (c) Behold planen og la 4.5-testen ta bare de `check/ok`-filene som ikke trenger 4.6 (med et minstetall). Da testes ikke `match` før 4.6, og utvalget må velges av et filter som også kan ta feil.

Valg: **(a)**. Det gir en hel sjekk uten stubber etter 4.5, og testen trenger ikke filter. `check.rs` er bare 551 linjer og `exhaust.rs` 270, så 4.5 blir større, men ikke uoversiktlig. Arbeidet committes i deler som hver er grønne (E9999 forsvinner del for del). Planen får revisjon 2: 4.6 heter nå «Feilsiden» og har de samme akseptansetestene som før.

## D117 – Hvordan kroppene testes før uttrykkene er portet (V10.4.4)
V10.4.4 porterer `body.rs` (skop, setninger, blokker, unifisering, tilordning). Men hver setning sjekker uttrykk, og uttrykkene (`expr.rs`) er V10.4.5. Kroppene kan derfor ikke sammenlignes med Rust uten at noe av `expr.rs` finnes. Alternativer:
- (a) Vente med testen til 4.5. Da er 4.4 ikke bevist når den committes, og planen sier at hvert delsteg har sin egen akseptanse.
- (b) En midlertidig, forenklet `expr` bare for testen. Da testes kode som kastes, og ikke den som skal brukes.
- (c) Portere hele `body.rs` og den første delen av `expr.rs` nå, med de ekte funksjonene: literaler, navn (`ident`, `found_type`, `self_member`, `member`, `member_seen`, `instantiate`), `self`, parenteser, tupler, lister, ordbøker, unære og binære operatorer (`unary`, `numeric`, `arith`, `binary`), indeks, `!`, `if` (`if_expr`), `conds` og alle mønstre (`pattern`, `case_pattern`). Resten av `expr_inner` (kall, medlemmer, `.navn`, `as`, `is`, `match`, `do`, closures) og hjelperne `comptime_pure`, `effects` og `sendable` gir en tydelig intern feil (`E9999 not ported`) til de portes i 4.5 og 4.6. Hullet føres i `docs/STUBS.md`.

Valg: **(c)**. Funksjonene som portes nå, er de endelige, så testen beviser kode som blir stående. Testen `varde_bodies_match_rust_sample` sammenligner hele dumpen (feil, uttrykkstyper, oppløsninger, deklarasjoner) med Rusts `check_program` på:
1. Genererte programmer (fast LCG-frø) med frie funksjoner, generiske funksjoner, en struct, en klasse, en enum og en feiltype, der kroppene bruker alle setningsformene og bare uttrykkene i (c). Mange av dem har feil med vilje.
2. Håndskrevne kilder som når hver melding i `body.rs` som kan nås uten `vis`-blokker. Testen krever at Rust faktisk gir hver av disse kodene på utvalget, så dekningen ikke kan forsvinne i stillhet.

På Varde-siden kjører driveren i testen `declare_program` og så `check_fn_body` for hver funksjon i brukerfila, i id-rekkefølge, slik Rusts `bodies` gjør. Programmene har ikke felt med startverdi, konstanter, `vis`, tjenester eller protokollkrav, så de andre delene av `check_program` gir ingenting for dem (Rust kjører dem likevel, og en forskjell ville vist seg som avvik). Bibliotekets kropper sjekkes ikke i Varde ennå; de bruker kall og gir ingenting i dumpen uten bibliotek. Det kommer i 4.6.

Meldingene om `vis` (E1007, E1010) og om felt (E1016) nås fra delene av `check_program` som kommer i 4.6, og testes der. Tilordning til medlemmer (`p.x = 1`) går gjennom `member_expr` og testes i 4.5.

## D116 – Formatet på typedumpen og hvordan feilkoder leses (V10.4.1)
Dumpen fra D108 er skrevet ut i `crates/varde-cli/tests/support/type_dump.rs` (Rust) og `compiler/type_dump.varde` (Varde). Tre valg måtte tas:
**1. Hvordan typer skrives.** Alternativer: (a) bare Rusts visning (`Punkt`), (b) visningen med id bak hvert deklarert navn (`Punkt#149`), (c) en egen strukturform med id-er (`Named(149,[])`).
Valg: **(b)**. Med (a) ser to typer med samme navn like ut, for eksempel brukerens `Task` og bibliotekets. (c) er vanskeligere å lese når en test feiler. Med (b) blir deklarasjons-id-ene en del av sammenligningen. Det endrer D109, som sa at tallene ikke sammenlignes direkte. Grunnen er at porten følger Rusts rekkefølge (D112), så en annen nummerering er selv et avvik. Et slikt avvik gir mange ulike linjer, men skjuler ingen feil. Type-id-er (`TyId`) skrives aldri i dumpen og sammenlignes bare i enhetstesten av typetabellen (4.2).
**2. Hva som tas med.** Uten bibliotek tas brukerens del med: deklarasjoner fra den første i brukerfila og utover (generiske parametre i brukerfila har ingen fil, men får id etter den), navn som peker dit og tabelloppføringer i fil 1. Med bibliotek (`with_std`) tas alt med, også `known`. Typeargumentene i en oppløst funksjon sorteres på id, fordi Rust lagrer dem i rekkefølgen fra en `HashMap`. `rust_checker_dump_is_deterministic` viser at ingenting annet i dumpen avhenger av hash-rekkefølge.
**3. Hvordan koden til en feil finnes.** Rust lagrer bare den engelske teksten, og koden er malen teksten passer i først (`messages::lookup`) i hele katalogen. Alternativer: (a) Varde skriver koden sjekken brukte, (b) Varde lager den engelske teksten og slår den opp i hele katalogen i Rusts rekkefølge (`lookup_full`), slik Rust gjør.
Valg: **(b)**. Bare (b) gir alltid samme kode, argumenter og norske tekst som Rust. Ett tilfelle viser forskjellen: meldingen til E1014 («'self' cannot be changed here …») passer også i malen til E1013 («'{}' cannot be changed here …»), som står før. Derfor vises E1014 aldri med sin egen kode, verken i Rust eller i Varde. Den står som uoppnåelig når `type_error_sites_are_covered` kommer (4.7), og Rust-katalogen endres ikke.
Parserens `dump_errors` (V10.3) slår fortsatt opp bare i lexer- og parserdelen. Det er bevist likt med Rust på hele parserkorpuset. Tar en senere mal noen gang en parsermelding, viser parsersammenligningen det som `WrongCode`.

## D115 – Skriving til et tabellelement: all Varde-kode først, så adressen (V10.4.0)
Funn (V10.4.0, proben `element_write_order`): `t.xs[2] = t.vokse()`, der `vokse` legger til elementer i `t.xs`, mistet skrivingen. Stage0 regnet ut elementets adresse først og kjørte verdien etterpå. Verdien flyttet tabellen til en større blokk og frigjorde den gamle, og skrivingen havnet i den frigjorte blokken. Det bryter spec §6 («no out-of-bounds access»). Det samme kunne skje med en indeks som endrer tabellen, og med argumentene til en `mut`-metode på et element (`t.ds[0].felt.leggTil(t.voksD())`).
Alternativer: (a) all Varde-kode i skrivingen kjøres før adressen regnes ut, (b) hold en ekstra referanse til blokken mens verdien regnes ut (minnesikkert, men skrivingen går fortsatt tapt), (c) oppdag konflikten og stopp programmet (som Swift), (d) dokumenter det som kjent hull.
Valg: **(a)**. Rekkefølgen blir:
1. indeksene og klasseinstansene på veien, fra venstre mot høyre;
2. verdien, eller argumentene til en muterende metode;
3. adressen, uten Varde-kode imellom;
4. skrivingen. Ved `+=` og lignende leses den gamle verdien etter den nye operanden, som i Rust for tall.

Det gjelder bare plasser som går gjennom et tabellelement (`writes_element`). `x = v` og `self.f = v` er uendret. Ordbøker gjorde allerede verdien først (`dict_set`).
- (b) gir stille tap av data. (c) er strengere enn spec og krever mer kjøretidssjekk. (d) er forbudt, fordi det er minneusikkert, og typesjekken vil skrive slik kode (`self.types[i] = self.lag()`).
- Synlig endring: et program som skrev til et element og endret tabellen i verdien, får nå riktig resultat (`… 53`, ikke `… 3`). Et program der verdien tømmer tabellen, stopper nå på indekssjekken i stedet for å skrive forbi slutten (`element_write_after_clear_traps`).
- Kjent hull (`docs/STUBS.md`): en Varde-`mut fn` som kalles på et element, kjører kroppen sin mens elementet er tatt ut. Når kroppen når den samme tabellen gjennom en klassereferanse, er det samme problem som over, og det er ikke løst her.

Bevis: `stage0_element_write_order`, `stage0_element_write_after_clear_traps` og `stage0_field_store_semantics`; `just ci` er grønn.

## D114 – Skriving inne i et felt i en klasse skjer på stedet (V10.4.0)
Funn (V10.4.0, kostnadsprobene): `self.xs[i] = v` på et tabellfelt i en klasse kopierte hele tabellen ved hver skriving. Med 2 000 elementer kostet én skriving 31 000 instruksjoner, med 20 000 elementer 490 000. `self.decls[i].antall += 1` kostet 1,9 millioner instruksjoner ved 20 000 elementer. En lokal tabell kostet 124 instruksjoner uansett størrelse. Grunnen er den samme som i D93: `unique_at` hentet feltet med en ekstra referanse, så `arr_reserve` og `unique` så to eiere og kopierte. Typesjekken endrer elementer i tabellfelt hele tiden (løste typevariabler, deklarasjoner som fylles ut), så den ville blitt kvadratisk.
Alternativer: (a) unngå tabellfelt i typesjekken, (b) la feltet gi fra seg referansen i `unique_at`, som D93 gjør for de innebygde metodene.
Valg: **(b)**. `arr_reserve` og `unique` overtar referansen de får og kjører ingen Varde-kode, så ingenting kan lese feltet mellom henting og tilbakelagring (`put_raw`). Feltet ender med en blokk med én eier, som før. Det er den samme blokken når ingen andre deler den, og ellers en kopi. Gjelder felt i klasseinstanser og celler (`unique: false`), ikke svake felt. (a) er en stille omgåelse og er forbudt (v10.4.md §10).
Bevis:
- `stage0_class_field_element_store_cost`: 212 instruksjoner per skriving ved både 2 000 og 20 000 elementer (forhold 1,00).
- `stage0_class_field_nested_store_cost`: 249 (1,00).
- `stage0_class_field_nested_append_cost`: 503 (1,00).
- `stage0_field_store_semantics`: kopier, aliaser, sammensatt tilordning, structs i tabeller, structfelt og ordbøker gir samme logg som stage0 før endringen, utenom den ene linja D115 retter, og ingenting lekker.

## D113 – Stakkbudsjett og grenser i typesjekken (V10.4)
Rust-typesjekken er rekursiv over uttrykkene. Parseren slipper gjennom en høyde på opptil 1 000 (lange kjeder av `+`, `.`, kall) og en dybde på 100. Motoren har 10 000 rammer.
Alternativer: (a) port rekursjonen rett og mål, (b) skriv alt iterativt fra start, (c) innfør en egen, lavere grense i Varde-sjekken.
Valg: **(a)**, med en målt grense. Delsteg 4.0 måler rammer per nivå i en stage0-probe. Målt: hvert Varde-kall bruker én ramme, også metoder med `throws` og `try`. En syklus på tre metoder når 3 332 nivåer (`stage0_recursion_frames_per_call`). Høyde 1 000 tåler dermed opptil ni kall per nivå. Delsteg 4.8 krever at sjekken av de største lovlige trærne (høyde 1 000, dybde 100) går uten trap, med en målt margin, slik som stakktesten i V10.3. Blir marginen for liten, gjøres akkurat den funksjonen iterativ og føres her. (c) er forbudt: Varde skal godta det Rust godtar.

## D112 – Typesjekken porteres funksjon for funksjon (V10.4)
Alternativer: (a) port Rust-sjekken én til én med samme funksjonsnavn, (b) skriv en ny sjekk etter spesifikasjonen og sammenlign bare resultatet.
Valg: **(a)**, slik som parseren (V10.3). Feillisten skal være lik Rust tegn for tegn, også rekkefølgen og oppfølgingsfeilene, og det oppnås bare med samme algoritme: samme rekkefølge på deklarasjon, oppløsning, initialisering og kropper, og samme unifisering (`Var`, `occurs`, `solve`, `fits`). Rapporten får en tabell Rust-funksjon → Varde-funksjon. Endringer som Varde krever (ingen `HashMap`, ingen lånte referanser), står i D109 og D110.

## D111 – Standardbiblioteket gis til sjekken som tekst (V10.4)
Rust bygger `std/prelude.varde` og `std/tindr.varde` inn i kompilatoren og parser dem som én fil.
Alternativer: (a) Varde-sjekken får den samme sammenslåtte teksten som parameter og parser den med Varde-parseren, (b) Varde-sjekken leser filene selv, (c) en ferdig tabell med bibliotekets deklarasjoner genereres.
Valg: **(a)**. I testene gir driveren teksten. I V10.5 bygges den inn som en konstant i Varde-kompilatoren. (b) krever filtilgang i kompilatoren, som ABI-en ikke har. (c) ville vært en skjult kopi av typesjekken. Feil i biblioteket rapporteres for seg, som i Rust, og skal alltid være null.

## D110 – Tabellene i Varde-sjekken er sorterte, med binærsøk (V10.4)
Rust bruker `HashMap` for typeinterning, uttrykkstyper (`ExprTypes`) og oppløste kall (`resolved`), og `BTreeMap` for globale navn. Varde-ordbøker er lister med lineært oppslag, og rekkefølgen må være deterministisk.
Alternativer: (a) sorterte tabeller med binærsøk i en egen fil (`compiler/table.varde`), (b) Varde-ordbøker, (c) en hashtabell skrevet i Varde.
Valg: **(a)**. Det er deterministisk og raskt nok til at testene holder tidsbudsjettet. (b) blir kvadratisk på store filer. (c) er fartsarbeid og kommer etter V10 (D102). Målt i V10.4.0: innsetting av nøkler som kommer nesten i rekkefølge (spennene til uttrykkstypene, som registreres når hvert uttrykk er ferdig) koster det samme ved 2 000 og 20 000 oppføringer (forhold 1,19). Nøkler i tilfeldig rekkefølge koster omtrent proporsjonalt med tabellen (forhold 8,39 fra 500 til 5 000). Sorterte tabeller brukes derfor bare der nøklene kommer nesten i rekkefølge eller tabellen er liten (internerte typer: hundrevis til noen tusen). Typer sammenlignes gjennom nøkkelteksten, fordi stage0 ikke kan bruke `==` på verdier som inneholder tabeller (`stage0_known_gap_equality_with_arrays`). Nøkkelen for uttrykkstyper og oppløste kall er den samme som i Rust: `(fil, start, slutt)`. To uttrykk med samme spenn deler dermed oppføring som i Rust, og V10.5 kan slå opp på samme måte som Rust-laveringen.

## D109 – Typer og deklarasjoner har id-er i opprettelsesrekkefølge (V10.4)
Rust gir `TyId` og `DeclId` i den rekkefølgen typene og deklarasjonene lages. Varde gjør det samme, fordi porten følger samme rekkefølge (D112). Testene sammenligner likevel ikke tallene direkte (D108), slik at et avvik i nummerering ikke skjuler eller lager feil. *Endret i D116:* deklarasjons-id-ene står i dumpen og sammenlignes. En egen test sjekker at to kjøringer gir samme id-er (determinisme).

## D108 – Hva Varde-typesjekken leverer, og hvordan den sammenlignes med Rust (V10.4)
Rust-sjekken gir fire ting som laveringen bruker: feillisten, typen til hvert uttrykk (`ExprTypes`), hva hvert kall og navn viser til (`Env.resolved`) og deklarasjonene med signaturer (`Env.decls`, `globals`, `known`).
Alternativer: (a) sammenlign bare feillisten, (b) sammenlign alle fire i en kanonisk tekstdump, (c) sammenlign interne strukturer felt for felt.
Valg: **(b)**. En Rust-dumper (`tests/support/type_dump.rs`) og en Varde-dumper (`compiler/type_dump.varde`) skriver samme tekst:
- feillinjer som i V10.3 (kode, spenn, argumenter, engelsk og norsk tekst);
- én linje per uttrykkstype, sortert på spenn, med typen skrevet ut som Rusts `display`;
- én linje per oppløst kall eller navn, med deklarasjonens fulle navn og løste typeargumenter;
- én linje per deklarasjon med signatur, generiske parametre, grenser, felt og caser.
Dumpen bruker navn og utskrevne typer, ikke tall-id-er (D109). (a) ville latt feil typer gå gjennom til V10.5. (c) ville bundet Varde til Rusts minneoppsett. Sammenligneren får feilklasser som i V10.3 (manglende/ekstra feil, feil type, feil oppløsning, feil signatur), og testes selv med mutasjoner.

## D107 – Varde-lexeren bruker Unicode-tabeller generert fra Rust
Funn (V10.3.8): differensial-fuzzeren fant tre avvik i V10.2-lexeren. Alle gjelder bare tegn utenfor ASCII.
1. **Mellomrom:** Rust bruker `char::is_whitespace` (Unicode White_Space). Varde kjente bare til 9 av tegnene; U+2003, U+3000, U+0085 og andre ga «unexpected character».
2. **Navn:** Rust bruker `char::is_alphabetic` og `char::is_alphanumeric`. Varde brukte 14 omtrentlige tegnområder. Bokstaver som `ạ` (U+1EA1), etiopisk og thai ga feil i Varde. Tegn som ikke er bokstaver, for eksempel det greske spørsmålstegnet U+037E, ble godtatt som navn.
3. **E0014 og E0001:** Rust gir E0014 bare for U+0300–U+036F, og bare når tegnet ikke er en bokstav (U+0345 er en bokstav). Varde ga E0014 for fire andre områder også. Rust skriver kontrolltegn i E0001 som `\u{..}` (`escape_default`); Varde skrev dem rått.
4. **Etter en tegnfeil:** Rusts `skip_after_error` hopper over navnetegnene som følger rett etter, så `§truetrue` blir ett feiltoken. Varde gjorde det bare for tall og ga et eget navnetoken etterpå. Dette rettes i lexerens hovedløkke for alle feil utenom strenger (som har sin egen regel, D105). Fila `e_unicode_error_then_name` viser tilfellet.
Alternativer for punkt 1–3: (a) utvide områdene for hånd, (b) generere tabellene fra de samme `char`-metodene som referanselexeren bruker, (c) dokumentere avviket som et kjent hull.
Valg: **(b)**.
- `crates/varde-cli/tests/unicode_tables.rs` skriver `compiler/unicode.varde` (Unicode 17.0.0): tre lister med tegnområder og et binærsøk (`unicode_in`).
- Testen feiler hvis fila ikke er den Rust-verktøykjeden gir. `VARDE_WRITE_UNICODE=1` skriver fila på nytt.
- Lexeren bruker tabellene bare utenfor ASCII og laster dem ved første tegn som trenger dem.
- Tabellene er data fra Unicode, ikke kode (se `docs/third-party.md`). Valget gjør at begge lexerne følger samme Unicode-versjon.
- (a) ville gått i utakt ved neste Unicode-versjon. (c) bryter kravet om lik feilliste.
Bevis:
- `unicode_lookup_matches_rust_at_every_boundary`: 3 196 kodepunkter på og ved hver grense.
- Åtte nye filer i korpuset: `unicode_spaces` og `unicode_letters` i `tests/parse/ok`, og seks `e_unicode_*` i `tests/parse/err`.
- 2 600 fuzzmutanter er like Rust.

## D106 – Optimalisert WASM-motor i testene, og omfanget av dekningstestene i V10.3.6
**1. Motoren optimaliseres også i debug-bygg.** V10-testene kjører kompilatoren skrevet i Varde på vår egen WASM-motor (`varde-wasm`). Under `cargo test` var motoren uoptimalisert, og tolken tok nesten all tiden: én prøve med 1 760 ord til `keyword_hint` brukte 119 s.
Alternativer: (a) kjøre de tunge testene med `--release`, (b) `opt-level = 3` for `varde-wasm` i dev-profilen, (c) teste færre ord, (d) gjøre `keyword_hint` i Varde raskere først.
Valg: **(b)**. Ingen test endres, og alle testene i arbeidsområdet får fordelen. Debug-sjekkene (overflyt, `debug_assert`) står fortsatt på, fordi bare `opt-level` endres. Samme prøve tok 9 s etterpå. (a) ville krevd et eget release-bygg av alle testene. (c) ville svekket testen. (d) løser bare én test, og fart er ellers arbeid etter V10 (D102).
**2. Varianter i `keyword_hint_matches_rust_on_edit_variants`.**
- Alle nøkkelordene er med (40 engelske og 35 norske), også selve ordet (avstand 0, så det norske tilfellet E0122 er med).
- **Avstand 1:** alle fire endringene (innsetting, sletting, bytte, ombytting) på hver posisjon. Alfabetet er alle bokstavene i nøkkelordtabellene, pluss `q`, `æ` og `å`.
- **Avstand 2:** to endringer der det som settes inn eller byttes er `x` (en bokstav fra tabellene) eller `æ` (en bokstav utenfor dem, på to byte).
- Med hele alfabetet ville avstand 2 gitt flere hundre tusen ord per modus. Svaret avhenger bare av om tegnene er like tegnene i et nøkkelord, så de to bokstavene dekker begge tilfellene.
- Til sammen er det 110 446 ord i begge modi. Hele settet ligger i `just parser-slow` (8 deler). Hvert 64. ord og alle ordene på avstand 0 ligger i `just check` (D98).
**3. Feilsteder som ikke kan nås.** `parser_error_sites_are_covered` leser meldingene fra kildeteksten til `parser.rs`: 80 steder som gir 63 ulike meldinger. Fire av dem kan ikke utløses av noen fil, og de står med begrunnelse i testen:
- «expected '('»: `call_args` kalles bare når neste tegn er `(`.
- «expected a name»: alle stedene krever et navn først. Unntaket er en closure-parameter etter `,`, men der rulles hodet tilbake.
- «expected a message name»: `message`/`melding` er bare medlem når et navn følger.
- «expected 'if'»: `if_expr` har alltid minst én gren.
Fire fraser i tabellen hører til `.vapi`-leseren og ikke til parseren («a module name», «a handle type name», «a function name», «a type: i32, i64, f64 or a handle»). Planens tall «32 steder og 33 fraser» er derfor erstattet med det testen leser ut av kildeteksten.
**4. `parse_cases.rs` får én linje.** Planens §14 sier at eksisterende testfiler ikke endres. Men §8.5 krever at filene med `// partial:` også sjekkes av `parse_cases`, og den testen stopper ved ukjente nøkler i hodet. Da ville linjenumrene i `// at:` blitt feil. Nøkkelen `partial` godtas derfor (tre linjer, ingen sjekk er fjernet eller svekket). Alternativet var å legge `// partial:` etter kildeteksten, men da er den ikke en del av hodet.
**5. P12-fila.** Den første P12-fila viste ikke regel P12, fordi ingen feil ble kastet på grunn av samme startpunkt. Den har fått nytt innhold, der setningen ved `)` feiler på samme sted som skilletegnfeilen foran og ikke gir en feil til. Den gamle fila beholdes som `e_recover_open_paren_at_close.varde`, så korpuset ikke blir mindre.

## D105 – Varde-lexerens strenger og prefikstall følger Rust nøyaktig
Funn (V10.3.6): de nye feilfilene viste tre avvik i V10.2-lexeren som korpuset ikke hadde avdekket. (1) `0b2` og `0o9`: Rust sjekker «bokstav rett etter tallet» (E0005) før «ingen sifre etter prefikset» (E0007), og sifre teller som bokstaver; Varde gjorde det motsatt. (2) En interpolasjon over et linjeskift (`"\(1` + linjeskift + `)"`): Rust gir E0013, Varde ingen feil. (3) `"\("` uten avslutning: Rust gir én feil, Varde to. Årsaken til (2) og (3): Rust leser strenger rekursivt (`string` → `interpolation` → `string`), og første feil avbryter hele literalen, etterfulgt av `skip_after_error`. Varde hoppet i stedet over interpolasjonen med egne regler (kommentarer, linjeskift) og fortsatte etter en feil.
Alternativer: (a) lappe de tre tilfellene, (b) skrive strenglexingen om etter Rusts struktur: `string_parts` og `interpolation` kaster ved første feil, og `string` gjør Rusts `skip_after_error`, (c) la avvikene stå som kjente hull.
Valg: **(b)**. (a) ville latt andre varianter av samme forskjell stå, og (c) bryter kravet om lik feilliste. `\u{...}` leses som Rusts `u32::from_str_radix` (valgfri `+`, ingen overflyt).
Følge for V10.2-testen `varde_lexer_matches_rust_on_corpus`: den sammenligner `lex` (V10.2-kontrakten uten flyttallsverdier, D96) med Rusts `lex_all`. To nye filer har et for stort flyttall i hovedstrømmen, der Rust gir E0006 og `lex` etter kontrakten ikke gjør det. Slike kilder tas ut av akkurat den testen (filteret sjekker Rusts E0006). De er fullt dekket av `lexer_with_number_pass_matches_rust_lex_all`, som kjører `lex_values` mot `lex_all` på hele korpuset.
Bevis: alle 290 feilkilder og alle 228 ok-kilder gir samme dump i Varde og Rust (`parse_err_corpus_matches_rust_0..3`, `parse_ok_corpus_matches_rust_0..7`), og alle lexertestene fra V10.2 og V10.3 er grønne.

## D104 – Commit-punktet for enum-caser gjelder bare inne i kroppen
Funn (V10.3.5): planen (§5.6) sier at nodene til en enum-case blir permanente når casen legges i `cases` (P8), og at `members` ruller tilbake til `max(mark, commit_mark)`. Men `commit_mark` var global. Når hele enumen droppes etterpå (for eksempel `enum E {\n a(Int), b(` uten `}`: kroppen gir feil ved EOF, og P1 dropper deklarasjonen), ville filløkka da ikke rulle tilbake `Int`-noden til `a`. Den ville bli foreldreløs, men Rust har ingen slik node fordi hele enumen er borte.
Alternativer: (a) global `commit_mark` som i planen, (b) `members` husker `commit_mark` og `cases` ved start og setter dem tilbake når kroppen er ferdig, også ved feil (`defer`), (c) ingen commit; `members` regner selv ut hvor langt et feilende medlem kan rulles tilbake.
Valg: **(b)**. Det er planens regel, avgrenset til kroppen der casene hører hjemme. Inne i kroppen beholdes ferdige caser (P8). Utenfor kroppen ruller P1 tilbake hele deklarasjonen, slik Rust dropper den. (c) ville gitt samme svar, men flyttet regelen bort fra `commit`, som planen og invarianttestene bruker. Rusts `&mut Vec<Case>` er feltet `cases` på `Parser`, fordi et kast i Varde ikke kan levere tilbake en delvis liste.
Bevis: `enum_p8` og `enum_p8_tail` (casene før feilen står) og `enum_d104_eof` og `enum_d104_eof_then` (enumen droppes uten foreldreløse noder) i `parse_declaration_files_match_rust`, med `check_ast` på hver fil.

## D102 – Fart: Oliver vil ha et veldig raskt språk; arbeidet kommer etter V10
Oliver sa 6. desember 2026 at Varde skal være veldig raskt, og at det skal forbedres når V10 er ferdig. Det er vedtatt av ham.
- Rekkefølgen står: V10 (self-hosting) gjøres ferdig først, uten omveier for optimalisering. Unntaket er når en test ellers ikke holder tidsbudsjettet (D98).
- Første arbeid etter V10 er et fartsarbeid for kompilatoren og den genererte koden, før resten av V11. Kravene og målingene skrives i en egen plan før arbeidet starter.
- Trege steder som oppdages under V10, føres her, med målt tall:
  1. **Varde-lexeren bygger nøkkelordtabellene på nytt for hvert ord** (`english_keywords()` og `norwegian_aliases()` lager nye lister ved hvert kall, og `symbol_at` lager symbollista ved hvert symbol). Målt: ca. 17 ms per kilde på 25 byte i debug-tolken (V10.3.4, del 3). Mulig retting: tabeller laget én gang per lexer, eller oppslag på lengde og første byte.
  2. **`lookup_message` leter gjennom hele katalogen for hver feil.** Målt: ca. 12 ms per feil i debug-tolken. Mulig retting: oppslag på meldingens første ord.
  3. **Tolken i testene er treg:** ca. 9 µs per `leggTil` og 6 µs per lesing i debug (V10.3.3). Lange uttrykk (1 000 ledd) tar flere sekunder. Dette er stage0-tolken, ikke Varde-koden selv; tallene måles på nytt med AOT-motoren.
  4. **Hele filer gjennom `parse_source` tar ca. 41 ms per linje** i debug-tolken (635 linjer med konstanter på 26 s, V10.3.4 del 6). Det meste er lexeren (punkt 1). Måles på nytt når punkt 1 er rettet.
  5. **Delvis rettet (V10.3.6, unntaket for tidsbudsjettet):** `symbol_at` slår opp på bytene i stedet for å prøve 44 strenger, `//` og `/*` sjekkes på bytene, og nøkkelordtabellene bygges ved første ord i stedet for ved hvert ord. Lexertesten gikk fra 57 til 29 s på strøm. Målingene etterpå er usikre, fordi maskinen gikk på batteri.
  6. **Rettet (V10.3.6, D106):** WASM-motoren er nå optimalisert (`opt-level = 3`) også i debug-bygg. Alle testene i arbeidsområdet gikk fra 264 s (på strøm) til 71 s (på batteri). Tallene i punkt 1–4 er målt med den gamle motoren. De må måles på nytt før fartsarbeidet etter V10.
  7. **`keyword_hint` i Varde lager begge nøkkelordlistene og regner 40 redigeringsavstander med nye lister for hvert ord.** Målt: ca. 5 ms per ord med den optimaliserte motoren (110 446 ord på 8 × 132 s). Mulig retting: tabellene og tegnverdiene til nøkkelordene lages én gang per parser.
  8. **Dype bomber er svært trege i Varde** (V10.3.8, målt med den optimaliserte motoren). 10 000 nøstede `(`, `[` eller typer tar ca. 115–120 s, og 10 000 blokker, closures, `if` eller mønstre tar ca. 40 s. Rust bruker millisekunder. Parseren stopper ved dybde 100, så tiden går til gjenopprettingen eller lexingen av resten. Det ser kvadratisk ut, og årsaken bør finnes først i fartsarbeidet. Kjeder på 100 000 ledd tar 10–48 s.
  9. **Avkortingstestene tar lang tid** (V10.3.9). `parser_truncations_match_rust_0..7` parser hver ok- og err-fil kuttet etter hvert token, med hele parseren fra start hver gang. Testfila `parse_source_varde` tok 798 s i `just parser-slow`, nær grensen på 900 s, så grensen er hevet til 1 800 s. Testene er ikke gjort mindre. Fartsarbeidet etter V10 bør gjøre dem raske; da kan grensen settes ned igjen.
  10. **Rettet (V10.4.7, D120):** tabellen over uttrykkstyper var kvadratisk når nøklene kom i uorden (41,8 millioner flyttinger for 13 742 oppføringer). Med en sidebuffer tar selvsjekken av kompilatoren 65 s. Resten av sjekken er ikke målt i detalj; tabellen over oppløste kall (`resolved_index`) og typeinterningen har samme form og bør sees på i fartsarbeidet.
  11. **Store bomber i typesjekken er trege** (V10.4.8, målt med `checker_survives_bombs`, fire drivere samtidig). 10 000 lokale navn i én funksjon tar 171 s, 10 000 feil 153 s, 10 000 funksjoner 90 s og en enum med 10 000 caser 25 s. Rust bruker under ett sekund. Lokale navn slås trolig opp lineært i skopet, og feillisten sorteres med innsetting; begge blir kvadratiske. Ikke rettet nå, fordi testene holder budsjettet (`just types-slow`).

## D101 – Parserfunksjonene utvider `Parser` med `extend`, fil for fil
Planen (§4.1) deler parseren på flere filer (`parser_core`, `parser_expr`, `parser_item`), mens §4.2 sier at hver Rust-funksjon blir én Varde-funksjon med samme navn på `class Parser`. Varde har ingen delvise klasser.
Alternativer: (a) alle metodene i én `class Parser` i `parser_core.varde` (ca. 3 500 linjer i én fil); (b) frie funksjoner med parseren som første parameter (`fn ty(p: Parser)`); (c) `extend Parser { … }` i hver fil; (d) nytt språktrekk for delvise klasser.
Valg: **(c)**. `extend` finnes allerede i språket (V3, `examples/21_protokoller.varde`) og virker på klasser i samme pakke. Metodene beholder Rusts navn og den implisitte mottakeren, så regel 1 i §4.2 holder uten omdøping. (b) ville kollidert med `AstDumper`-metodene `ty`, `expr` og `block` og krevd prefiks. (a) gir én svært stor fil. (d) er et språkvalg som ikke hører hjemme i V10. Feltene står fortsatt bare i `parser_core.varde`, fordi en utvidelse ikke kan legge til lagrede felt (E1026).

## D100 – Lisensen er VTL 1.0
Oliver har byttet `LICENSE` til VTL 1.0 (5. desember 2026), en proprietær lisens felles for Varde og Tindr OS, «for å gjøre den mer egnet for produktene». Det er vedtatt av ham; denne beslutningen gjør resten av repoet likt.
- SPDX-linjen i alle sporede filer er `SPDX-License-Identifier: LicenseRef-VTL-1.0` (`LicenseRef-` er SPDX-formen for en lisens som ikke står på SPDX-lista). `Cargo.toml` har `license = "LicenseRef-VTL-1.0"`. `AGENTS.md` §6 og `README.md` sier det samme.
- Unntak: `tests/spec/` er tredjepartsdata under Apache-2.0 (VTL §12 sier at tredjepartslisenser gjelder for sine deler). Taggene `v0`–`v9` er utgitt under Apache-2.0 og forblir det (VTL §26.2); historikken skrives ikke om. Journalen og rapportene beskriver fortiden og er ikke endret utover sin egen SPDX-linje.
- **App-malen** (`templates/app/`): alternativer: (a) VTL også her, (b) beholde Apache-2.0, (c) ingen lisenslinje. Valg: **(b)**. Malen kopieres inn i brukerens eget prosjekt, og VTL sier at apper laget med Varde kan distribueres og selges. Med VTL-linjen ville hver ny app starte med en lisenslinje som ikke gjelder brukerens egen kode; (c) bryter regelen om SPDX-linje i hver fil (D6). Oliver kan overstyre dette.
- Merknad til Oliver: kontaktadressen i `LICENSE` er skrevet `support@konfindesiell.no` (tre steder), mens nettstedet er `tindr.konfidensiell.no`. Teksten er ikke endret, fordi lisensen er hans.

## D99 – Varde-lexeren gir E0010 samme forslag som Rust
Funn (V10.3.3): Rust-lexeren legger et forslag på E0010 («string is missing its closing quote»): sett inn `"` der skanningen stoppet, altså ved linjeskiftet eller slutten av området (`lexer.rs`, `end_of_line`). V10.2-lexeren i Varde hadde ikke noe forslag, fordi `LexError` bare har kode, spenn og én detalj. Lexer-differensialene sammenlignet ikke forslag, så hullet var usynlig. Parseren skal gi hele feillisten med forslag (planens §8), også for lexerfeil (M1) og for første feil i `lex_range` (som blir en parserfeil).
Alternativer: (a) regne ut forslaget i `merge_errors` (første linjeskift etter strengstarten), (b) et valgfritt felt `suggestion: Suggestion?` i `LexError`, satt av lexeren der Rust setter det, (c) vente til V10.3.4.
Valg: **(b)**. Bare lexeren vet hvor skanningen stoppet; (a) ville gjette, og grensen for et `lex_range`-område gjør gjetningen feil. Feltet er valgfritt og starter som `nil`, så V10.2-koden og V10.2-testene er uendret (de bygger ikke `LexError` selv). `Suggestion` ligger i `compiler/diagnostics.varde`, felles for lexer og parser.
Bevis: lexer-dumpen i `tests/support/lex_dump.rs` skriver nå forslaget (`|SUG:start:slutt:hex`) på begge sider. Den brukes av lexer-med-verdier (hele korpuset) og av `lex_range_matches_rust`. Begge er grønne. Når forslagets slutt flyttes én byte med vilje, feiler `lexer_with_number_pass_matches_rust_lex_all` på `tests/parse/err/e_string_unclosed.varde`.

## D98 – Lexer-med-verdier deles: fast delmengde i `just check`, resten i `just parser-slow`
Funn (V10.3.2): `just check` var grønn på 4:10, men testbinærene brukte 218 s, nær planens grense på 240 s (§13). `numbers_varde` sto for 74,7 s, mest på `lexer_with_number_pass_matches_rust_lex_all` over hele korpuset (6 deler med 56 kilder hver). På en strupet maskin gikk `cargo test --workspace` over 300 s, og `just ci` stoppet.
Alternativer: (a) beholde alt i `just check` og heve grensen, (b) dele testen etter §13: en fast, deterministisk delmengde i `just check` og resten som `#[ignore]` i `just parser-slow`, (c) færre kilder totalt.
Valg: **(b)**. (a) endrer en grense i planen for å få grønt, og (c) reduserer dekningen. Med (b) kjører `just ci` fortsatt hele korpuset.
- `just check` (delene `lexer_with_number_pass_matches_rust_lex_all_0..5`) tar alle kilder fra gruppene `tests/parse/err` og `synthetic`, hver femte tallfil (fra den første, som har de faste verdiene) og alle seks feilgrensetilfellene.
- `just parser-slow` (de nye delene `…_rest_0..5`, `#[ignore]`) tar alle andre kilder.
- Hver kilde har ett flagg (rask eller treg), så de to delmengdene er disjunkte og til sammen hele listen. `lexer_sources_are_split_without_loss` teller i tillegg at den raske delmengden er nøyaktig err-filene, de syntetiske kildene, hver femte tallfil og de seks grensetilfellene, og at den trege er alt annet.
- Ingen testnavn er fjernet. De gamle navnene finnes fortsatt og kjører nå den raske delmengden; sju nye navn er lagt til.
- Den samme regelen brukes for `lex_range_matches_rust` (V10.3.3): den tar 12 s og ligger helt i `just check`, til budsjettet krever en deling.
Målinger: se journalen (V10.3.3, del 1).

## D97 – Varde-lexeren legger ikke til E0126; det gjør parserens sammenslåing
Funn (V10.3.2): når en fil har mer enn 50 feil, la V10.2-lexeren (`compiler/lexer.varde`) selv til E0126 («too many errors; stopping after 50») ved filens slutt. Rusts `lex_all` gjør ikke det. Den stopper bare, og E0126 legges til av `parse_marked` (M4) etter at lexer- og parserfeil er slått sammen, med spennet til feil nr. 51. V10.2-differensialen så aldri forskjellen, fordi ingen fil i korpuset hadde mer enn 50 feil.
Alternativer: (a) beholde E0126 i lexeren og fjerne den i parserens sammenslåing, (b) fjerne den fra lexeren, slik at lexeren er lik `lex_all` og M4 gjør som i Rust.
Valg: **(b)**. Rust er oraklet, og med (a) ville to steder eie samme regel. Ingen test låste lexerens E0126; katalogteksten for E0126 er uendret. Bevis: det nye tilfellet `synthetic/error_limit` i `lexer_varde` (55 ukjente tegn) feiler med den gamle lexeren (`ERR|E0126` der Rust har neste token) og består med rettingen. Korpuset til `lexer_varde` gikk fra 257 til 258 filer.

## D96 – E0006 sjekkes inne i lexerløkka med et flagg, ikke i et pass etterpå
Funn (V10.3.2): Rust-lexeren gir E0006 inne i løkka (`lexer.rs:466`), og løkka stopper når den har mer enn 50 feil (`lexer.rs:206`). E0006 teller altså med i grensen. Et tallpass etter V10.2-lexeren, som planen beskrev i §7.4, kan ikke alltid gjenskape Rusts kutt. Eksempel: 50 ukjente tegn, så `1e999`, så ett ukjent tegn til. Rust stopper etter 51 feil, men et etterpass ville gitt 52 (`lexer_error_limit_counts_e0006` viser begge Rust-tallene).
Alternativer: (a) etterpass som i planen, (b) E0006 i parserens `primary` (forkastet allerede i §7.4), (c) et flagg `float_values` i `Lexer`, av i `lex` (V10.2-kontrakten) og på i den nye `lex_values`, som sjekker flyttallet på samme sted i kontrollflyten som Rust: etter «followed by a letter» og før heltallsgrenen.
Valg: **(c)**. Det gir Rusts semantikk også ved feilgrensen. V10.2-kontrakten og -testene står, fordi `lex` er uendret. Parseren skal bruke `lex_values`, og `lex_range` (D90) skal bruke samme flagg. §7.4 sin begrunnelse for å holde V10.2 uendret gjelder fortsatt; bare mekanismen endres. Bevis: `lexer_with_number_pass_matches_rust_lex_all` (hele korpuset, tallfiler og feilgrensetilfellene, mot Rusts `lex_all` med verdier) gir 0 avvik.

## D95 – Langsiktig veikart V10–V15 og IDE-plan
Oliver har bestemt rekkefølgen etter V9: V10 (self-hosting) først, så V11 (modent språk), V12 (utviklerverktøy), V13 (pakkeøkosystem), V14 (avanserte språkfunksjoner og Varde IDE 1.0) og V15 (klar for produksjon). IDE 1.0–4.0 er en egen plan. Begge står i `docs/ROADMAP.md` og `docs/IDE-ROADMAP.md`, på enkelt norsk.
Vedtatt: rekkefølgen; V11 startes ikke før V10 er ferdig og verifisert; IDE-arbeid startes ikke før V14 og går aldri foran V10; push bare når Oliver ber om det.
Ikke vedtatt: tekniske krav for V11–V15 og IDE-versjonene. De skrives i `docs/milestones/` før hvert arbeid starter. De åpne spørsmålene står samlet i `docs/ROADMAP.md`.
`AGENTS.md` peker nå på `docs/ROADMAP.md` i loopen og har en egen del om dokumentasjon (§8).

## D94 – AST-invariant 8 (spenninneslutning) og dybdegrensen for verdityper
Spørsmål S7 i `docs/milestones/v10.3.md`: ligger et barns spenn alltid innenfor forelderens i Rust-AST-en?
Målt i V10.3.1 (`ast_child_spans_are_inside_parent_spans`): 0 unntak i 302 korpusfiler og 16 356 trær med til sammen 1 227 109 noder (korpuset pluss avkorting og sletting av ett token ved opptil 50 tokengrenser per fil).
Alternativer: (a) gjøre det til invariant 8 i `ast_check.varde`, (b) bare dokumentere målingen.
Valg: **(a)**. Den Rust-side testen holder påstanden sann for oraklet; skulle Rust-parseren endres slik at den brytes, feiler den testen før Varde-invarianten gir falske feil. Samtidig rettes planens anslag for verdinøsting: §5.7 sa «høyst ca. 7 nivåer» og en grense på 8, men skjemaet speiler Rust én-til-én og har den lengste kjeden `Ast → Node → NodeKind → Item → ItemKind → TypeDecl → Member → MemberKind → FnDecl → GenericParam → Ident → Span` (12). `ast_value_types_are_acyclic` krever ≤ 12. Ved opprydding koster hvert nivå ca. to tolkerammer (B6), altså rundt 24 rammer per node, langt under 9 998 (B5). En grense på 8 ville ha krevd et skjema som avviker fra Rust.

## D93 – Stage0: innebygde tabellmetoder på klassefelt endrer feltet på stedet
Funn (V10.3.1, planens §11.2): `self.xs.leggTil(x)`, `fjernSiste()` og `fjernAlle()` på et felt i en klasseinstans kopierte hele tabellen ved hvert kall. Grunnen er at `take` i `varde-ir` gir feltets verdi med en ekstra referanse (et felt i en delt instans kan ikke flyttes ut mens argumentene evalueres), så `arr_reserve` så to eiere. 2 000 tillegg brukte opp 100 millioner instruksjoner; AST-differensialen tok 200 s, og lexer-klassen i V10.2 har samme mønster.
Alternativer: (a) omgå det i Varde-koden (lokale tabeller i stedet for felt), (b) flytte feltet ut før argumentene evalueres, (c) la feltet gi fra seg referansen *etter* at argumentene er evaluert, rett før den innebygde metoden, og lagre resultatet rått tilbake.
Valg: **(c)**. Den innebygde metoden kjører ingen Varde-kode, så ingenting kan lese feltet mellom slippet og tilbakelagringen. Betydningen er den samme som før: feltet ender som metoden anvendt på verdien som ble tatt før argumentene (også når et argument selv endrer feltet). (a) er forkastet (stille omgåelse, forbudt i §11.2); (b) ville la argumenter som leser feltet, se en flyttet verdi. Gjelder bare de tre innebygde `mut`-metodene på tabeller, ikke svake felt og ikke Varde-metoder. Bevis: `stage0_class_field_mutation` (aliasing, kopier, strenger, ingen lekkasje; utdata identisk med kompilatoren før endringen) og `stage0_class_field_append_is_amortized` (20 000 → 40 000 elementer: forhold 2,00). AST-differensialen på hele korpuset gikk fra 200 s til 8,5 s.

## D92 – Spec §3 får `compiler_decl`
Spørsmål S6: finnes det avvik mellom spec §3 og Rust-parseren? Dekningstesten for AST-varianter (`ast_variants_covered_by_corpus`, V10.3.1) fant at `ItemKind::Compiler` ikke hadde noen fil i korpuset og ingen produksjon i spec §3.1 (kjent fra planen).
Valg: Rust er oraklet og har rett: spec §3.1 får `| compiler_decl` i `item`, og §3.4 får `compiler_decl = ( "compiler" | "kompilator" ) ident "{" { member sep } "}"` med en setning om enhetens ABI (D78). Ny fil `tests/parse/ok/compiler_unit.varde` dekker regelen (`every_grammar_rule_has_a_case` krever det). Ingen andre avvik ble funnet av dekningstestene; full likhet mellom grammatikken og parseren bevises ikke av dette, men av differensialen fra V10.3.4.

## D91 – Stage0s `Float(String)` og `UInt64(String)` rettes ikke i V10.3
Spørsmål S1 i `docs/milestones/v10.3.md`: skal de kjente stage0-hullene `Float(String)` (ikke korrekt avrundet) og `UInt64(String)` (`nil` over `Int`-området) rettes som del av V10.3?
Alternativer: (a) rette begge i V10.3.0 før parseren, (b) egen stage0-oppgave utenfor V10.3, (c) la dem stå uten videre.
Valg: **(b)**. V10.3-parseren bruker ingen av dem (D88: verdiene regnes med heltall i Varde, og AST-en bærer bitmønsteret), så de påvirker verken parserens korrekthet eller bevisene. En korrekt avrundet `Float(String)` i runtime er et eget arbeid av samme størrelse som `numbers.varde` og hører til kjøretiden, ikke kompilatoren. (c) er forkastet: hullene står allerede i `docs/STUBS.md`, og V10.3.0 legger inn prober (`stage0_known_gap_*`) som beskriver dagens oppførsel nøyaktig, slik at en retting må oppdatere probene og STUBS med vilje. Regelen i planens §11.2 gjelder fortsatt fullt for alle stage0-begrensninger V10.3 *støter på*.

## D90 – Interpolasjon i Varde-parseren via `lex_range`
Funn: Varde-lexeren har ingen inngang for et delområde (`Lexer.run` setter `pos` og `end` selv), og Rust-parseren lexer hver interpolasjon på nytt med `lex_range` (`parser.rs:1755`). Den ytre lexeren hopper over innholdet i `\( … )` tegn for tegn.
Valg: `compiler/lexer.varde` får en ny funksjon `lex_range(source, start, end, norwegian) -> Lexed`, uten endring i eksisterende oppførsel. Starttilstanden er nøyaktig Rusts `lex_range_all`: `pos = start`, `end`, filens `norwegian`, `seen_directive = false`, `nesting = 0`, ingen linjeskift/mellomrom før første token, BOM bare når `start == 0`, spenn relative til hele kilden. Bare første feil returneres (etter tallpasset i D88), og den blir en parserfeil, slik den gjør i Rust. Testes direkte mot Rusts offentlige `varde_syntax::lex_range` (V10.3.3).

## D89 – Streng differensial mellom Varde-parseren og Rust-parseren
Alternativer: (a) bare første feil og «begge godtar/avviser», (b) hele AST-en for feilfrie filer og første feil ellers, (c) hele AST-en og hele feillisten for hver fil, også filer med feil.
Valg: **(c)**. Det er det eneste som beviser lik oppførsel, siden `parse_all` alltid leverer et (delvis) tre. Dumpen er kanonisk og uten `NodeId`; den sammenlignes som eksakt tekst, uten normalisering. Sammenligneren testes selv med mutanter (manglende, ekstra, ombyttede og flyttede feil, endrede noder), og Varde-dumperen bevises mot Rust-dumperen på hele korpuset før parseren finnes. Korpuset er V10.2s 257 filer pluss ekstra; antallet per kilde har nedre grenser som bare kan økes. Ingen «dokumenterte avvik» uten egen D-beslutning; gaten krever 0 avvik. Detaljer: planens §8.

## D88 – Tallverdier i Varde-parseren: egen eksakt parsing, bitmønster i AST-en
Funn: stage0s `Float(String)` er ikke korrekt avrundet, `UInt64(String)` gir `nil` over `Int`-området, og prelude har ingen `Float` ↔ bits-konvertering.
Alternativer: (a) bruke `Float(String)`, (b) eksakt parsing i Varde med en `Float` i AST-en, (c) eksakt parsing i Varde med bare heltall og bitmønsteret i AST-en.
Valg: **(c)**. Parseren bruker ikke `Float`-typen. Heltall regnes med `UInt64` og forhåndssjekk; flyttall med én eksakt heltallsalgoritme (`BigNat`, avrunding til nærmeste med partall ved likhet etter IEEE 754 binary64, én avrunding også for subnormale tall, metning av eksponenten). AST-en bærer `floatLit(bits: UInt64)`, så V10.5 kan skrive `f64.const` uten konvertering. E0006 legges i `parse_source` som et pass over tokenstrømmen (flyttallstoken → `feil`-token + lexerfeil, som i Rust), og samme pass kjøres i `lex_range`-veien, der Rust gjør feilen til en parserfeil. Begrunnelse for plasseringen: V10.2-kontrakten og testene står uendret (D77), og semantikken blir lik Rust i begge veier. Bevis uten sirkularitet mot tre uavhengige orakler (Rusts `parse::<f64>`, vektorer konstruert fra IEEE-definisjonen med heltall, og faste definisjonsverdier). Detaljer: planens §7.

## D87 – Feilhåndtering i Varde-parseren med `throws`
Alternativer: (a) `throws` og `try`, (b) en egen resultat-enum på hvert kall.
Valg: **(a)**. Rust-parseren bruker `R<T> = Result<T, Diagnostic>` og `?`; med `throws`/`try` portes hver funksjon én-til-én med samme kontrollflyt. Feilen kastes som `enum ParseFailure: Error { failed(ParseError) }` og fanges bare der Rust kaller `record` etter en `Err` (import/item, medlem, setning) og der Rust selv fanger (`sep`). Lagret tilstand (`depth`, `height`, `ctx`, tokens ved interpolasjon) gjenopprettes med `defer`. D78 gjelder bare kompilator-ABI-ens inngangsfunksjon, ikke parseren.

## D86 – AST-en i Varde-parseren er en arena med `NodeId`
Alternativer: (a) rekursive enumtrær som Rust-AST-en, (b) én arena med `NodeId`, (c) arena for uttrykk og rekursive trær ellers, (d) fem separate arenaer.
Valg: **(b)**. Målt i stage0: rekursive typer virker, men opprydding av en rekursiv enumkjede bruker ca. to tolkerammer per nivå og gir trap ved 4 999 nivåer (kallstakken er 10 000 rammer). I arenaen er kantene `Int`-er, så opprydding er en løkke over nodene, uavhengig av treets høyde. Noder finnes bare for de fem Rust-typene med eget spenn (`Item`, `Block`, `Expr`, `Pattern`, `Type`); alt annet er innebygde verdityper. Barn pekes på med typede id-er (`ItemId`, `BlockId`, `ExprId`, `PatId`, `TypeId`, hver en struct med feltet `node: Int`) over én felles nummerrekke, slik at en forveksling blir en kompileringsfeil. Valgfrie barn er `T?`. `Ast` har filfeltene (ingen rotnode). Noder legges til i den rekkefølgen Rust bygger verdiene (barn før forelder); en enhet som droppes ved gjenoppretting, rulles tilbake, med commit-punkt for enum-caser som Rust beholder. (d) er forkastet fordi fem nummerrekker gjør V10.4-tabellene og invariantene mer kompliserte. Skjemaet låses først i V10.3.1, etter kontroll mot spec §3, Rust-AST-en og korpuset. Detaljer: planens §5.
**Skjemalås (V10.3.1):** `compiler/ast.varde` er låst i commit `1755230`. Endringer etter dette krever en ny D-beslutning og oppdatering av `tests/support/ast_dump.rs`, `ast_build.rs` og `compiler/ast_dump.varde` i samme commit.

## D85 – Innebygd x86-64-kjøring: verktøyet er bygget, men ingenting er kjørt nativt
Funn: denne maskinen er en Apple M5 (arm64, macOS). Den kan ikke kjøre x86-64-kode nativt, og det finnes ingen indirekte vei: Rosetta 2 er ikke installert (`arch -x86_64` gir «Bad CPU type in executable»; installasjon krever administratorrettigheter, og `sudo` er forbudt), målet `x86_64-apple-darwin` er ikke installert, det finnes verken Docker, qemu eller Lima, repoet har ingen CI-konfigurasjon og ingen `origin`. x86-64 er derfor fortsatt bevist bare i vår emulator (D41). Ingen test i denne oppgaven har kjørt x86-64-instruksjoner.
Alternativer: (a) late som om emulatoren eller en oversetter er «nativ», (b) ikke bygge noe før maskinvare finnes, (c) bygge verktøyet nå, rapportere det som ignorert på denne maskinen og bevise det som *kan* bevises her med en uavhengig dekoder.
Valg: **(c)**. (1) `crates/varde-aot/tests/native_x86.rs`: 8 tester som kompilerer IR med x86-64-koderen, mapper koden kjørbar (skriv, så `mprotect` til lesbar og kjørbar) og kjører den på CPU-en gjennom en trampoline som går inn slik en vert gjør (ekstern stakkonvensjon, `r15` = instansen, valgfri skjev stakk, forhåndssatte callee-saved registre). Vertsfunksjonene er egen maskinkode (`tests/native/x86_stubs.s`, assemblert av LLVM og sjekket inn som byte): de sjekker selv sin stakkjustering, teller kall og overskriver alle caller-saved registre og alle SSE-registre. Testene er `#[ignore]` på alt som ikke er x86-64 Unix og vises som «ignored», aldri som bestått; `just x86-native` skriver det eksplisitt. Under Rosetta skriver testene «TRANSLATED: not native hardware». (2) `tests/x86_disasm.rs` (`just x86-static`, nå en del av `just ci`): LLVM dekoder den genererte koden. Det er *ikke* kjøring, men en dekoder som ikke deler historie med koderen eller emulatoren: 1 264 funksjoner og 263 663 instruksjoner uten én ugyldig instruksjon, hver inngang vi rapporterer er en instruksjonsgrense, hvert kall gjennom et register (243 eksterne, 118 indirekte) er enten pakket inn i justeringssekvensen fra D84 eller et `call_indirect`, og stubbene stemmer med assemblerkilden. (3) De delte IR-byggerne er flyttet til `tests/support/programs.rs` slik at emulator- og nativtestene bruker samme programmer og modeller.
Ikke gjort: ingen installasjon av Rosetta eller mål, ingen CI-fil (ingen `origin`). Harnessen er aldri kjørt noe sted; den er bygd slik at den feiler høyt (tellere og kontroller krever at vertsfunksjonene faktisk kjørte; krasj regnes som feil), men første kjøring på x86-64 kan avdekke feil i selve harnessen. Se `docs/reports/x86-native.md`.

## D84 – x86-64: stakken justeres dynamisk rett før hvert eksternt kall
Funn: System V AMD64 krever at `rsp` er et multiplum av 16 umiddelbart før en `call` (altså 8 modulo 16 ved inngang til kalleen). Vertskall og `memory.grow`-kroken ble kalt uten justering: 127 av 128 kall i testene var feil, og det eneste riktige var en tilfeldighet (to rammer med motsatt paritet i en nestet kjede). Justeringen ved et eksternt kall er en funksjon av to ting Varde ikke styrer: (1) hvordan verten justerte sitt eget kall inn (den eksterne stakkonvensjonen sier ingenting om det; antall pushede argumenter flytter `rsp` med 8 per argument), og (2) rammens geometri (`push rbp`, `k` lagrede registre, `sub rsp, n`, og vertskallets fem lagringer, alle i multipler av 8).
Alternativer: (A) statisk justering overalt: avrund rammer til 16, pad ved hver intern kall med oddetall stakkargumenter, pad i vertskallets lagringer, og la tunken justere dynamisk uansett siden verten ikke lover noe; (B) dynamisk justering rett før hvert eksternt kall; (C) bare tunken justerer dynamisk og resten holdes statisk justert.
Valg: **(B)**. Den er selvstendig og riktig uansett inngangsjustering og uansett midlertidige pushes: `mov rax, rsp; and rsp, -16; sub rsp, 16; mov [rsp], rax; call; mov rsp, [rsp]` (30 byte, fem instruksjoner mer per eksternt kall). Ingen endring i rammer, interne kall, tunken, den eksterne inngangen eller Tindr-kontrakten, og ARM64 er urørt. Det gamle `rsp` ligger i en slot over returadressen (en del av vår ramme) og lastes tilbake. Eksterne kall har ingen stakkargumenter (høyst fem registerargumenter), så ingenting må kopieres. (A) og (C) endrer hver sti som rører stakken og kan gi paritetsfeil på steder testene ikke når; prisen for (B) er fem instruksjoner per kall som allerede kaster bort et vertskall.
Gjort: `call_external` brukes på de to grensene som kaller ut av koden (vertskall og vekstkrok). `call_indirect` går til en Varde-tunk (ingen krav), og ekstern inngang er uendret. Emulatoren sjekker nå selv justeringen ved hvert eksternt kall (feiler kjøringen og logger `rsp`), uavhengig av koderen. Se `docs/reports/x86-abi-audit.md`.

## D83 – x86-64: `r10` lagres rundt vekstkroken; alle eksterne kall revidert
Funn (revisjon etter D82): `r10` er en callee-saved verdi-hjemme i Varde-konvensjonen, men en vanlig `extern "C"`-funksjon (vertskall, `memory.grow`-kroken) kan overskrive den under System V AMD64. Vertskall lagret den allerede; vekstkroken lagret ingenting, så en verdi i `r10` levende over `memory.grow` ble ødelagt. Feilen er eldre enn D82 (da gjaldt den også `rsi`, `rdi`, `r8`, `r9`; D82 gjorde de fire flyktige), og emulatoren skjulte den fordi den lot hver vert la registre stå urørt.
Alternativer: (a) lagre `r10` rundt kroken, (b) gjøre `r10` flyktig (fire callee-saved registre, flere spill, men ingen lagring rundt eksterne kall), (c) en egen mekanisme/trampoline for eksterne kall.
Valg: **(a)**. Det er den minste riktige endringen og berører bare den ene grensen som manglet lagring. `SYSV_CLOBBERED_CALLEE_SAVED = [r10]` er avledet av `INT_MAP`, og en enhetstest feiler hvis `INT_MAP` endres slik at listen ikke lenger stemmer. Emulatoren overskriver nå alle caller-saved registre (`rax`-resultatet, `rcx`, `rdx`, `rsi`, `rdi`, `r8`–`r11`) og alle SSE-registre etter hvert vertskall.
Ikke endret: ekstern inngang, Tindr-kontrakten, ARM64. Ikke løst (målt): vertskall og kroken kalles med `rsp` som ikke er 16-byte justert (127 av 128 kall i testene); System V krever det, og en vert med SSE-justerte lagringer kan feile. Se `docs/reports/x86-abi-audit.md`.

## D82 – x86-64: registerargumenter internt, stakkbasert inngang utad (tunk)
Alternativer: (a) bytt hele inngangen til registre og si fra til Tindr, (b) behold den stakkbaserte inngangen utad med en generert tunk per funksjon og bruk registre internt, (c) la stakken stå (D66 slik den var).
Valg: **(b)**, godkjent av Oliver. Repoet beviser ikke hvordan Tindr kaller en x86-64-eksport (kilden er ikke tilgjengelig; instansregisteret `r15` krever en wrapper uansett), så den dokumenterte og testede stakkkonvensjonen utad er uendret. Tindr-kompatibilitet er fortsatt ikke verifisert mot Tindrs egen kode.
Gjort i tre trinn, hvert for seg grønt: (1) hver funksjon starter med en tunk, `Code.entries` er den eksterne inngangen og `Code.internal` er kroppen, og direkte kall går til `internal`; (2) interne kall bruker `rdi, rsi, rdx, rcx, r8, r9` og `xmm0`–`xmm5`, resten på stakken i parameterrekkefølge, og tunken flytter stakkargumentene inn; (3) `rsi, rdi, r8, r9` er flyktige i registerfordeleren (samme mekanisme som ARM64, D80), så kallere sparer dem ikke og kalleer pusher dem ikke.
Følge: `call_indirect` går gjennom tabellen, som verten bygger fra `Code.entries` (eksterne), så indirekte kall passerer tunken. Det er bevisst: å legge interne adresser i tabellen ville ha endret hva `runtime::layout` får og dermed Tindrs kontrakt. Utad trashes `rsi, rdi, r8, r9` ved retur (de var før bevart ved et uhell); SysV regner dem som flyktige, så en vert som følger plattform-ABI-en merker ingenting. Ingen ytelse er målt (D41); bare korrekthet og kodemål er bevist. Se `docs/reports/x86-d66.md`.

## D81 – AOT: kostnaden lå i bladstien, ikke i den trege stien
Alternativer: (a) fortsette å trimme den trege stien (to stakkgrensesjekker, entry-testen to ganger, kompakt ramme), (b) måle hver operasjon først og bare gjøre det målingene støtter.
Valg: **(b)**. Målt: kompakt ramme og fjerning av bladstiens stakksjekk ga ingenting; `mov w0, w0` på bladstiens retur kostet 3,5 µs (9 %) fordi en 32-bits selvflytting ikke kan elimineres og ligger på kallets avhengighetskjede. Gjort: (C) et resultat som allerede ligger i `x0` flyttes ikke (`recursion` 39,1 → 35,1 µs), (A) entry-sjekken flyttes fra funksjonens start til starten av den frameless utgangen, (B) den originale entry-blokken går rett til den trege siden når ingenting annet grener til den (A+B: −0,4 µs, 61 → 56 ord).
Bevart: hver sti trapper på nøyaktig det den gjorde før; ingen sjekk er fjernet. C bygger på at backenden aldri forutsetter null øvre halvdel av et `i32`-register (utvidelser og adresser nullstiller selv) og at øvre halvdel av et 32-bits resultat er uspesifisert i plattform-ABI-en; testen `nothing_depends_on_the_upper_half_of_an_i32` beviser det for de stedene et skittent register kan nå en forbruker.
x86-64: undersøkt, ikke implementert (se `docs/analysis/aot-slow-path-and-x86.md`): ingen ledige caller-saved registre uten å ta fra de ni allokerbare, parametere på stakken, og ingen måling mulig (D41). D66 først.

## D80 – AOT: caller-saved registre, frameless blad og shrink-wrapping som tidlig utgang
Alternativer: (a) bare flere mikrooptimaliseringer (D79 viste at de ikke flytter `recursion`), (b) generell shrink-wrapping med live-range-splitting, (c) caller-saved registre for verdier uten kall over seg pluss frameless blad og en spekulativ, frameless tidlig utgang for funksjoner som har kall.
Valg: **(c)**. (b) krever at verdier som beregnes før rammen og lever over første kall flyttes mellom registerklasser; det er mye mer kode og mye mer å bevise for samme gevinst på de mønstrene vi faktisk har (basistilfelle før rekursjon). Designet står i `docs/analysis/aot-shrink-wrap.md`; resultatene i `docs/reports/aot-shrink-wrap.md`.
Evidens før koding: et håndlagt frameless blad-prefiks foran den genererte `tree`-koden ga 49,3 → 35,1 µs.
Gjort (kun ARM64): fem flyktige heltallsregistre (`x6`, `x7`, `x8`, `x14`, `x15`) som bare går til intervaller uten kall inni; funksjoner uten kall, callee-saved registre, spill og stakkargumenter får ingen ramme; for funksjoner med kall der entry-blokken er rene instruksjoner som ender i `br_if` mot en kort ren kjede som returnerer, kopieres prefikset foran (nye registre, parametrene blir i `x0`–`x5`), og rammen settes opp først i en ny blokk `S`. Registre i den frameless regionen må ha fått flyktige registre uten spill, ellers forkastes delingen. Flerargument-kanter bruker parallell registerflytting i stedet for å gå via stakken.
Bevart: stakkgrensesjekken gjøres også i frameless kode (en funksjon trapper likt om optimalisereren fjernet rammen eller ikke); `x86-64` er uendret (ingen flyktige registre, ingen frameless funksjoner).
Funnet underveis: (1) en verdi definert før en blokks første instruksjon (blokk- eller funksjonsparameter) og brukt etter et kall som er den første instruksjonen, ble feilaktig lagt i et flyktig register. Fanget av `tests/run/errors.varde`, rettet og dekket av et uavhengig livsløpsorakel. (2) Release-SIGBUS i `jit`-testene: trampolinene i testdriverne overskrev `x28` (callee-saved i plattform-ABI-en) uten å gjenopprette den; bevist ved at den gamle trampolinen krasjer og den nye ikke, og rettet i alle tre driverne.
Gjenstår: effekten er målt bare på ARM64; mønsteret dekker tidlig utgang, ikke vilkårlig shrink-wrapping; rene bladfunksjoner med spill eller stakkargumenter har fortsatt ramme.

## D79 – AOT: dødlagringselimering, sammenslått sammenligning og forgrening, og hva som ikke hjalp
Alternativer: (a) bare mål på nytt, (b) kutte instruksjoner i `recursion`-kjernen (døde lokale, `cset`+`cmp`+`b.eq`, hopp til neste blokk, tatt gren rundt stakkfellen), (c) shrink-wrapping og caller-saved allokering i `regalloc`.
Valg: **(b)** nå, **(c)** utsatt. Ny `crates/varde-aot/src/dce.rs` fjerner rene instruksjoner og blokkparametere ingen leser (livsløpsanalyse over blokkene; instruksjoner som kan feile, rører minne eller kaller beholdes; entry- og `br_table`-mål røres ikke). ARM64-backenden slår en sammenligning som bare mater en `br_if` sammen med grenen (også når bare `mov`-er står imellom), hopper ikke til blokken som kommer rett etter, og legger stakkoverflyt-fellen etter epilogen så vanlig vei faller igjennom. Tester: `crates/varde-aot/tests/dce.rs` (4), hele spesifikasjonskorpuset på ARM64 og x86-64 (emulator), fuzz og `just ci`.
Måling: `tree`-kjernen gikk fra 63 til 56 ord og `recursion` fra 50,6 til 49,6 µs (1,90 til 1,87x i Rusts trege modus). Det er nesten ingenting, og det er forklaringen: kjernen gjør 32 765 kall på ~50 µs, altså ~5 sykluser per kall uavhengig av antall instruksjoner. Å fjerne seks instruksjoner og ett lagret register endret ikke tiden. Den bærende kjeden er at hvert kall lagrer og henter alle brukte callee-saved registre (`stp`/`ldp`), og verdiene som lever over kallet går gjennom minnet med store-to-load-forwarding (~4–5 sykluser) i hvert nivå. Rust (LLVM) unngår det med shrink-wrapping: blad-stien lagrer ingenting. Dette er en tolkning som passer alle målingene, ikke et bevis.
Følge: `recursion` er fortsatt ~1,9x mot Rusts trege modus og ~2,2–2,4x mot den raske, så 2x-målet er ikke solid oppfylt. Å nå det krever (c) (gjort i D80): lagre callee-saved registre først på stien som faktisk har kall, og la verdier uten kall over seg ligge i caller-saved registre. Det er en endring i registerfordeleren og kallkonvensjonen, ikke et lokalt grep, og er ikke gjort. x86-64 er ikke målt (D41).

## D78 – Kompilator-ABI-en bruker `Kompileringsresultat`, ikke prelude-`Result`
Alternativer: (A) la prelude-`Result<[UInt8], String>` bli ABI-en, gjenkjent på navn (Clais upubliserte patch), (B) la ABI-en være `-> [UInt8]` og skille feil med en global feilregistrer, (C) en egen, strukturelt verifisert enum `Kompileringsresultat { ok([UInt8]) feil(String) }`, (D) som C men i en delt `compiler/abi.varde`.
Valg: **C**, med enumen deklarert inline i testene. A ble forkastet fordi `Result` er generisk og bibliotekstyrt: å gjøre den til en permanent kontrakt med Tindr låser prelude-API-et, og gjenkjenning på navn godtar enhver bruker-enum som heter `Result`. B ble forkastet fordi `throws` bruker et globalt feilregister som ABI-et ikke leser. D utsettes til V10.5: en delt fil gir ingen ny sikkerhet før den ekte kompilatoren finnes.
Følge: `compiler_entry` verifiserer enumen etter struktur (navn, ingen generics, nøyaktig to cases `ok([UInt8])` og `feil(String)`; rekkefølgen er fri, tag og nyttelastforskyvning utledes av deklarasjonen). `throws` og `async` avvises, prelude-`Result` avvises med en melding som siterer den påkrevde deklarasjonen, og `-> [UInt8]` godtas fortsatt til V10.5. Statuskodene 0 (modul klar), 1 (kildefeil, UTF-8-diagnostikk) og 2 (ugyldig inndata) er uendret, så `docs/FOR-TINDR.md` trenger ingen endring. Den utgåtte kontrakten «ingen feilstatus» i D76 er dermed oppfylt; V10.1b-gaten gjenstår. Se `docs/reports/v10.1b-abi.md`.

## D76 – V10.1-akseptansen er en egen gate etter V10.2–V10.5
Alternativer: (a) la `kompilator`-enheten kalle en Rust-kompilator gjennom en ny vertsfunksjon, (b) skrive en minimal Varde-kompilator nå og kalle det V10.1, (c) la V10.1-infrastrukturen stå, ikke flytte akseptansekriteriet, og kjøre en eksplisitt hello-gate etter at frontend og backend finnes.
Valg: **(c)**. (a) er forbudt: Rust ville gjort selve kompileringen, og D75 sier at bare plattform, motor, vert og harness får være Rust. (b) ville startet V10.2/V10.3/V10.5 før milepælsgrensene og gjøre det uklart hva som er bevist; en liten demonstrator er dessuten ikke en full lexer eller backend.

V10.1a (byte-I/O, ABI-transport, flerfilspakker, deterministisk `Env`, harness) er levert. V10.1b er en egen hello-gate med uendret innhold i akseptansekriteriet: en ekte Varde-`kompilator` skal gjennom V9-ABI-en bygge en modul som `varde-host-mock` laster og kjører med forventet «hello»-utdata. Gaten krever også negativ kilde, ugyldig ABI-inndata og en rapportert kompilatorfeil. Den kan først kjøres når V10.2 (lexer), V10.3 (parser), V10.4 (minimal navneoppslag/typesjekk) og V10.5 (WASM-backend) finnes.

ABI-en måtte utvides før gaten (utvidelsen er levert i D78): `compiler_entry` godtok bare `fn kompilere(String) -> [UInt8]` og `varde_compile` returnerte 0 for enhver returverdi. En kompilatorfeil må få en egen status og et diagnostikkformat, ellers kan negativtesten ikke skille feil fra en tom modul. Dette er en V10.1b-oppgave, ikke en V10.2-oppgave. V10.1-merket settes ikke før gaten er grønn.

## D75 – Kompilatorlogikken skal være Varde; Rust beholdes som plattform
V10 krever at lexer, parser, AST, typesjekk, IR og WASM-kodegenerering skrives i Varde. Rust beholdes bevisst for `varde-wasm` (motor), `varde-aot` (native backends), `varde-rt` (layout), `varde-host-mock` (testvert), CLI/pakking/LSP og bootstrap-harnesset. Det er plattform- og vertsarbeid, ikke kompilatorlogikk. Stage0 er den eksisterende Rust-kompilatoren og brukes bare til å bygge stage1; etter det skal ingen kompilering kalle Rust-kompilatoren. En test leser stage2/3-modulenes importer og avviser alt utenfor `tindr` (og eventuelt verten harnesset tilbyr), så en skjult Rust-kobling blir synlig. Å porte hele den Rust-baserte pipelinen ord for ord er ikke målet; den Varde-skrevne kompilatoren kan ha en enklere backend så lenge semantikken og ABI-en er riktig.

## D74 – Kompilator-ABI og byte-I/O i Varde
V9-ABI-en er en Rust-`cdylib` med faste input-/resultatbuffere. Varde kan ikke eksportere vilkårlige funksjoner, så V10.1 legger til en additiv `kompilator`-enhet. Den genererer samme minne-ABI som V9: `varde_input_ptr`, `varde_input_capacity`, `varde_compile(len)`, `varde_result_ptr/len` og `varde_error_ptr/len`. Kompilatorforfatteren skriver en vanlig Varde-funksjon som tar kilde og gir `[UInt8]` eller diagnostikk; laveringen lager wrapperen. Dermed kan stage1/2/3 kjøres av samme harness som V9, og Tindr slipper en ny kontrakt.

Fordi en WASM-modul er vilkårlige bytes, får `std/` også `File.lesBytes`, `File.skrivBytes` og `String.fraBytes`. Kontraktens `file_read`/`file_write` er allerede bytebaserte, så kontraktsversjonen er fortsatt 0.8; endringene er additive og bryter ikke V9-apper. Filbasert bootstrap brukes bare som hjelpevei i harnesset, ikke som kompilator-ABI.

## D73 – Bootstrap: stage0–stage3 med stage2 == stage3 som bevis
Full selvhosting bevises i fire steg. Stage0 er Rust-kompilatoren som bygger stage1 (den Varde-skrevne kompilatoren). Stage1 bygger stage2 av sin egen kilde, og stage2 bygger stage3. Kravet er at stage2 og stage3 er byte-identiske; stage1 og stage2 trenger ikke være det, fordi stage0 og stage1 kan ha ulik kodegenerering. Stage2 og stage3 kjøres uten at Rust-kompilatoren er tilgjengelig. `just bootstrap` fra ren checkout bygger alt og feiler hvis hashene avviker. V10 erklæres ikke ferdig før stage2 == stage3, alle V9-eksempler og negative tester er grønne, og AOT-korpuset og benchmarkgaten er uendret. V9-taggen endres aldri.

## D72 – Selvhosting i V9 betyr kompilatoren på vår egen motor
Roadmapen sier «kompilatoren kompilert til WASM og kjørt på din egen motor (self-hosting)», og akseptansetesten sier at «kompilatoren bygger seg selv via sin egen motor». Kompilatoren er skrevet i Rust, så en bokstavelig bootstrap (en Varde-skrevet kompilator som kompilerer sin egen kilde) ville krevd at hele kompilatoren ble skrevet på nytt i Varde. Det er ikke gjort, og det er ikke en forutsetning for at Varde 1.0 kan brukes i Tindr.

Valget: V9 kaller det selvhosting når `varde` er bygget til `wasm32-wasip1`, lastet og kjørt av `varde-wasm`, og bygger Varde-programmer der – inkludert hele eksempelkorpuset, byte-identisk med den native kompilatoren. `just selfhost` er beviset. Rapporten sier eksplisitt at dette ikke er en full bootstrap, og `docs/STUBS.md` fører den gjenstående muligheten. En fremtidig Varde-skrevet kompilator kan bruke samme ABI og samme test; da blir bootstrap et eget prosjekt, ikke en skjult forutsetning i 1.0.

## D71 – Kompilatoren som WASM bruker et minne-ABI, ikke filsystem
To veier ble vurdert: (a) bygg `varde`-CLI-en for WASI og la den lese og skrive filer gjennom en WASI-vert, eller (b) bygg kompilatorkjernen som en modul med et lite minne-ABI. (a) krever en full WASI-implementasjon (preopens, `path_open`, `fd_read`, `fd_write`, stat, seek) i Tindr og gir kompilatoren en filsystemmodell Tindr ikke har. (b) gir Tindr nøyaktig det den trenger: kildebytes inn, modulbytes eller diagnostikk ut, uten rettigheter.

Valgt: (b). `crates/varde-selfhost` er en `cdylib` for `wasm32-wasip1` som eksporterer `varde_input_ptr`, `varde_input_capacity`, `varde_compile`, `varde_result_ptr`, `varde_result_len`, `varde_error_ptr` og `varde_error_len`. Status er 0/1/2 (OK, kildefeil, ugyldig inndata). Grensen er 4 MiB kilde, som er nok for eksemplene og de fleste apper, og som Tindr kan sjekke før den kopierer. Modulen har ingen fil-, nett- eller klokketilgang; den eneste importen som faktisk kalles, er `random_get` til Rusts `HashMap`-frø, og testverten gjør den deterministisk.

Målet `wasm32-wasip1` er låst i `rust-toolchain.toml`, fordi bygget ellers ikke er reproduserbart på en fersk maskin. Selve Rust-kompilatoren bygges fortsatt med cargo; det er ikke en del av ABI-et.

## D70 – Bildenummeret er en egen 32-bit parameter
D69 la bildenummeret i callback-tallet med 8 bits, fordi `ui_event` bare hadde `callback` å gå på. Det ga en påvisbar wraparound: etter 256 bilder ble et gammelt nummer gyldig igjen. V8.5 flytter bildet ut av tallet:
- `ui_begin(ui, generation)` gir verten bildet, og `ui_event(callback, generation, ptr, len)` gir det tilbake. Callback-tallet er `indeks * 4 + hendelse`; indeksen har hele i32-rommet (praktisk grense er minnet), og bildet er en egen i32.
- `generation`-globalen økes med én per `render` uten maskering. Den går rundt etter 2³¹ bilder, som ikke kan nås; en eksplisitt wraparound-policy er derfor ikke nødvendig, men grensen er dokumentert.
- Kontrakten er 0.8. Det er en signatur­endring i to funksjoner, ikke i `start`, `render`, `alloc` eller `resume`. AOT-hodet tar fem argumenter, så begge passer.
Alternativet — 16 bits bilde og 14 bits indeks — ville fortsatt gått rundt (etter 65 536 bilder) og ville krevd en ekstra mekanisme for å invalidere gamle numre. Et monotont 30-bits merke i callback-tallet ville krevd et oppslag fra merke til handler ved hver hendelse. Den separate parameteren er den minste løsningen som faktisk fjerner wraparounden.

## D69 – Callback-nummer hører til bildet; reload sammenligner former
Auditen i V8.4 fant tre svakheter utenfor closure-fingeravtrykket:
1. **Callback-nummeret var en ren posisjon.** Et nummer verten hadde fra et tidligere bilde kunne peke på en annen handler etter reload eller omtegning, og kjøre feil handling (ikke feil minne: `call_indirect` bruker alltid gjeldende tabell og avviser feil signatur). Løsningen er et bilde-nummer: `generation` økes med `(x + 1) & 255` i hver `render`, og callback-nummeret er `generation << 18 | indeks << 2 | hendelse`. `ui_event` ignorerer nummer som ikke hører til gjeldende bilde. Indeksen får 16 bits (65 536 handlere per bilde). Dette er en kontraktsendring: 0.7, fordi verten nå kan stole på at et gammelt nummer ikke treffer noe.
2. **Globale verdier ble kopiert uten typekontroll.** `set_globals` skriver `Value` etter posisjon, og reload sammenlignet bare antallet. Nå sammenlignes typen og mutabiliteten til hver global. En modul med samme antall og annen type avvises.
3. **Importsignaturer ble ikke sammenlignet.** En bevart closure kaller vertsfunksjoner etter importindeks; en ny modul med samme form men andre importer ville sendt kallet et annet sted. Nå sammenlignes modul, navn, parametre og resultater for hver importert funksjon.
Ventende operasjoner, meldinger og vertsgrensen ble gjennomgått på nytt: ingen import tar eller returnerer en funksjonsverdi, meldinger avviser closures i typesjekken (E1020), og alle asynkrone kall ligger i `pending`, som blokkerer reload. Indirekte kall er sikre fordi målet er en egen tabellplass med eget fingeravtrykk.

## D68 – Audit av closure-identitet: alle tabellplasser, kanonisk fingeravtrykk
Auditen av V8.2 fant fire svakheter (se `docs/reports/v8.2-audit.md`), og D67 er presisert slik:
1. **Alle tabellplasser**, ikke bare closure-literaler, får et fingeravtrykk, og det regnes ut etter optimaliseringen (`Module::seal_table`). En funksjonsverdi er en thunk i tabellen, og alle heap-blokker lagrer en drop-indeks i `DROP`; begge kan overleve reload. Uten dette kunne en bevart indeks nå en annen funksjon med samme signatur, og en feil drop-funksjon ville frigjøre feil felter.
2. **Kanonisk koding** i stedet for `Debug`: signatur, resultater, locals og hver instruksjon med tag, lengder og immediates. Ulike lokale typer eller NaN-payloads er ulik semantikk og skal gi ulikt input. Kodingen følger direkte kall, så en thunk som kaller en endret funksjon også endres.
3. **`transient` er bare hendelsesbehandlere.** V8.2 satte flagget for enhver closure som ble loweret i en `vis`-blokk. Typesjekken forbyr tilordning, men ikke kall, så en closure kunne lages i `vis`, lagres i `@tilstand` gjennom et kall og overleve reloaden usjekket. Nå øker `event_closure` en teller mens handlerens uttrykk loweres, og `closure()` nuller den mens kroppen loweres. En async-closures step-funksjon får samme flagg, fordi den bare nås fra oppgaver laget av den plassen.
4. **Versjonert metadata.** Payloaden starter med `CLOSURE_TABLE_VERSION`; verten krever nøyaktig én oppføring per tabellplass og transient ∈ {0, 1}, og avviser alt annet. `zip` alene lot en avkuttet tabell stå ukontrollert.
FNV-1a beholdes som billig endringsdetektor. Det er ikke en identitet og ikke kryptografisk: en tilfeldig kollisjon i begge felt er omtrent 2⁻⁶⁴, og en målrettet kollisjon krever betydelig regnekraft uten å krysse noen sikkerhetsgrense, siden kilden allerede er betrodd. Formatformatet har versjon, så et sterkere fingeravtrykk senere kan innføres uten å gjette.

## D77 – V10.2-lexeren bevarer literalskrivemåte; verdiparsing i V10.3
Spørsmålet var om lexeren skulle gi `heltall(u64)` og `flyttall(f64)` som Rust-lexeren, eller bevare normalisert literalskrivemåte. Å parse i lexeren krever en eksakt `u64`-til-desimalformatering og Rusts korteste `f64`-formatering for at differensialdumpen skal bli lik; det er kompilatorarbeid som hører hjemme i tallparsingen, ikke i tokeniseringen. Første versjon bevarer derfor skrivemåten uten `_`, med prefiks og eksponent, og testen sammenligner den samme skrivemåten på begge sider.

Alternativet var å utvide testen med en egen verdidump og la Rust være eneste kilde til forventede `u64`/`f64`-verdier. Det ville gjort testen sterkere på tall, men krevd en full formateringsimplementasjon i Varde før parseren finnes. Valget er bevisst midlertidig: V10.3 parser skrivemåten til verdier, og V10.2/V10.3 får egne tester for `UInt64`-grensen, `f64`-avrunding, `Infinity`/`NaN` og svært lange tall. Til da er dette en dokumentert avvik fra arkitekturens `heltall(Int)`/`flyttall(Float)` og står i `docs/STUBS.md`.
