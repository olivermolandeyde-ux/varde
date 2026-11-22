<!-- SPDX-License-Identifier: Apache-2.0 -->
# Midlertidige stubber

Ingen `todo!()` eller `unimplemented!()` finnes i koden (clippy nekter dem). Dette er bevisste forenklinger som skal bort:

| Hva | Hvor | Fjernes |
|---|---|---|
| Laveringen dekker tall, tekst, variabler, `if`/`while`/`for`/`guard`/`defer`, funksjoner, structs, klasser, metoder, `weak`-felt, enums, `match`, tupler, Optional, lister, ordbøker, områder, closures, konstanter og `@builtin`-metodene; resten typesjekkes, men gir E0294 «cannot generate code for it yet» | `varde-ir/src/lower.rs` | V4 |
| `comptime`-uttrykk beregnes der de brukes (samme resultat, siden koden er ren); ingen kjøring ved kompilering | `varde-ir/src/lower.rs` | V4 |
| En `mut fn` eller `+=` på en struct eller liste som ligger i et felt i en *klasse*, kopierer verdien først (riktig, men O(n)). Å flytte den ut krever at ingen annen referanse leser feltet samtidig (eksklusiv tilgang), som ikke sjekkes ennå | `varde-ir/src/lower.rs` (`take`) | V4 (optimalisering) |
| Ordbøker er en liste av par med lineært oppslag (O(n) per oppslag); `sortert()` er innsettingssortering (O(n²)) | `varde-ir/src/lower.rs` | V4 (optimalisering) |
| `Float("...")` regner siffer for siffer i `f64`; siste bit kan bli feil for lange tall | `varde-ir/src/rt.rs` | V5 |
| `store()`/`små()` endrer bare a–z og Latin-1-bokstaver (æ, ø, å, é, ...) | `varde-ir/src/rt.rs` | V5 |
| `mut fn` på en protokollverdi og `a?.m()` der `m` er en `mut fn` gir E0294 | `varde-ir/src/lower.rs` | V5 |
| Midlertidige verdier slippes på feilveien (`try` midt i et uttrykk) for tekst, regning, sammenligning, kall og argumenter, mottakere, closures-kall, konstruksjoner, tupler, enum-tilfeller, liste- og ordbok-literaler, indeksering og tilordning. Andre uttrykk (for eksempel `match`- eller `if`-uttrykk som delverdi av et større uttrykk med `try`) er ikke gjennomgått og kan lekke | `varde-ir/src/lower.rs` (`hold`, `stash`, `temps`) | V5 |
| Rekursjon dypere enn ca. 500–1000 nivåer gir felle («call stack exhausted») i mock-verten; programmene har ingen egen grense | `varde-host-mock` | V6 (egen WASM-kjører) |
| `s += "ab"` kopierer hele strengen hver gang (O(n) per tillegg); lister legges til i amortisert konstant tid | `varde-ir/src/rt.rs` | V5 |
| `Float32` skrives med f64-utvidelsen (0.100000001490116), ikke kortest mulige (D24 sier ikke noe annet) | `varde-ir/src/rt.rs` | V5 |
| `==` på tupler avvises av typesjekken (tupler er ikke `Equatable`) | `varde-types` | V5 |
| `Float` til `UInt64` gir felle fra 2^63 og opp, selv om verdien passer | `varde-ir/src/lower.rs` | V4 |
| `examples/18_moduler.varde` typesjekkes ikke: den importerer en modul fra en annen pakke. `varde pkg` pakker derfor én fil, og `varde.lock` har ingen avhengighetsgraf | `varde-types` | V9 (pakker) |
| `Camera`, `Microphone`, `VideoStream` og `AudioStream` har typer og står i kontrakten (`api/media.vapi`), men ingen metode er koblet til | `std/`, `varde-ir` | V6 (media) |
| Generiske protokoller (`Sequence<Element>`) sjekkes ikke for krav; `for` virker bare over lister, ordbøker, strenger og områder | `varde-types` | V5 |
| `comptime` sjekkes for renhet bare for `print` og `spawn`; selve kjøringen ved kompilering finnes ikke | `varde-types` | V4 |
| `varde-rt` har bare ABI-konstanter | `varde-rt` | V4 |
| En oppgave som ikke lenger er referert, blir frigitt uten at `defer` kjører; avbrytelse (`Avbrutt` ved neste `await`) mangler (D35) | `varde-ir/src/lower_async.rs` | V6 |

Fjernet i V5: `async`/`await`, apper, `vis`, tjenester, håndtak og hele kontrakt 0.3 er lavert og testet mot mock-verten; mock-verten dekker nå alle delene i kontrakten.

Fjernet i V4: V0-porten i `varde-types` og V0-formatet i `varde-ir` (meldingene E0290–E0293 er pensjonert).

Fjernet i V3: typesjekken dekker hele språket.

Fjernet i V2: parseren stopper ikke lenger ved første feil, og feilmeldinger finnes på norsk og engelsk med forslag.
- **V6, importerte minner/globale/tabeller:** tolken tar bare importerte funksjoner; en modul som importerer minne, global eller tabell avvises med `UnsupportedImport` ved lasting. Varde-`wasmgen` lager ingen slike, men det offisielle `.wast`-korpuset kan gjøre det. Retting: la `Host` levere minne/globale/tabell, eller avvis eksplisitt i `assert_*`-testene til V6 er ferdig.
- **V6, mockens modulbytes:** `varde-host-mock` lar modulbyttene ligge i minnet (`Box::leak`) fordi `Instance` låner dem (D36). Det gjelder bare testverten; hver ny tjenesteinstans etter en krasj legger igjen noen kilobyte. En fremtidig `Instance::from_owned(Vec<u8>)` (eid dekoding) fjerner behovet.
- **V6, korpuset utenfor MVP:** tekstmodulene assemblere av vår egen `tests/support/wat.rs`, men motoren leser bare MVP. Derfor hoppes moduler med import, tabell/element, referansetyper/SIMD, `v128` og blokktyper som er typeindekser (flerverdi-blokker) over; det gjelder 1676 av korpusets saker, hvorav 71 er merket «utenfor MVP» og resten er `module quote` og konstruksjoner assembleren ikke leser (blant annet `assert_exhaustion` og `get`-handlinger). Retting: flerverdi-blokker og tabeller i V7/V8 når Tindr trenger dem.

## V7 – kjøretid (oppgave 7, ferdig)
- **V7, kjøretidstestene på x86-64:** løst. `emu::every_run_test_matches_the_interpreter_on_x86` kjører alle 40 `tests/run`-programmene som x86-64-kode i emulatoren og sammenligner både loggen og «objects still alive» med tolken. Feilene som ble funnet og rettet på veien:
  - `select` på heltall valgte `b` når vilkåret var sant, så alle boolske uttrykk ble skrevet som `false` (`select_picks_an_int_by_condition`).
  - emulatoren lot `cmp r/m, imm` beholde SSE-flaggene fra en tidligere `ucomisd`, så hopp etter en flyttallssammenligning tok feil gren (`an_integer_branch_ignores_earlier_float_flags`).
  - vertskallet fikk argumentene sine i `rsi`, `rdi` og `r8`–`r9`, som er kallør-ødelagte under plattformens ABI, mens registerfordeleren regnet dem som levende over kallet. Det ga feil peker til `rt_release` og dermed både lekkasjer og over-frigjøring. `encode_host_call` lagrer nå `rsi`, `rdi`, `r8`, `r9` og `r10` rundt kallet.
  - stegbudsjettet i emulatoren er hevet fra 2 til 40 millioner, siden rekursive programmer kjører uoptimalisert kode.

## V7 – spec-korpuset (oppgave 8, ferdig)
- **Korpusdriveren er grønn uten `#[ignore]`.** 99 moduler gir 6 870 `assert_return` og 157 `assert_trap` med 0 feil på både x86-64 (emulert) og ARM64 (nativt) – nøyaktig tolketallene. De ni avvikene var ekte kodefeil: `f32.convert_i64_s/u` avrundet to ganger gjennom `f64` (`conversions.wast#409–412` og `#450–453`), og nedre grense for `i32.trunc_f64_s` var −2³¹ i stedet for −2³¹−1, eksklusiv (`#82`). Se D55.
- **3 122 former hoppes over.** Driveren instansierer fortsatt én modul om gangen, så en modul den ikke bygger (`module quote`, import, post-MVP) etterlater sine asserts uten instans. De største postene i utskriften er 1 209 asserts uten modul, 16 `table`-felt, 4 minne-med-data-snarvei og 3 `module quote`; resten er post-MVP-instruksjoner og dekodingsfeil (blant annet element-flagg 5 og blokktype 0x04). Retting: utvid dekoderen og assembleren i V8.
- **Rettet: alle konverteringene.** `i32.wrap_i64`, `i64.extend_i32_s/u`, `f32.convert_*`, fortegnsutvidelsene og `trunc_sat` er kodet i begge backends, og `conversions.wast` gir 526 `assert_return` og 67 `assert_trap` som tolken.
- **Rettet: f32-konverteringene** (`i32/i64.trunc_f32_s/u`, `i32.reinterpret_f32`, `f32.reinterpret_i32`) er kodet i begge backends; `f32.wast` gir 2 500 `assert_return` og 0 feil.
- **Rettet: skift, rotasjoner og `rem_s` ved overløp.** Skiftfeilene satt i emulatoren, ikke i kodegenereringen: `shift()` masket telleren med seks bit også for 32-bits operander (maskinvaren bruker fem), og `rol`/`ror` roterte i 64 bit uten å holde seg innenfor operandbredden. `rem_s(MIN, -1)` feller ikke lenger, men deler på 1 og får 0. Hele korpuset går nå grønt på begge arkitekturer: 6 276 `assert_return` og 90 `assert_trap`.
- **Moduler med importer bygges fortsatt ikke i driveren**, men de telles nå blant de 3 122 hoppede formene. Måltallet er nådd likevel, fordi de samme sakene også finnes i moduler uten importer. Å koble moduler sammen i driveren er utsatt til V8, der pakker og moduler får sin egen semantikk.
- `memory.grow` i emulatoren er begrenset til 1 024 sider og til modulens egen maks, siden bufferen eier tabellsiden på slutten.

## V7 – benchmark (oppgave 10, målt, målet ikke nådd)
- **AOT er omtrent 2,6–4,0x tregere enn Rust**, ikke innen 2x: `hash` og `memory` rundt 2,6x, `recursion` rundt 4,0x på ARM64 (to kjøringer; maskinen er ikke stille). `bench::aot_against_rust` er gaten og feiler i `just bench` til dette er rettet; ikke svekk den.
- **Årsaker, fra IR-en:** hver lokal leses og skrives gjennom en `Copy` til en fersk virtuell register, og konstanter lastes på nytt i hver iterasjon (hash-løkka er 11 IR-instruksjoner der Rust har 4). Kall legger argumenter på stakken og sparer alle allokerbare registre i prologen (D43). Tiltakene står som oppgave 10b.
- **x86-64 er ikke målt:** koden kan ikke kjøres nativt på denne maskinen (D41). Alle tall er ARM64 kjørt nativt.

## V7 – fuzz av kodegenereringen (oppgave 9, ferdig)
- **Fuzzdriveren er `crates/varde-aot/tests/fuzz.rs`** med to fôr: muterte korpusmoduler og genererte, garantert gyldige programmer. Begge sammenligner AOT mot `varde_wasm`-tolken.
- **Hoppet over i mutant-fôret:** moduler med import, `start`-funksjon eller `memory.grow`. Import og `start` gir tolk og AOT ulikt utgangspunkt her (start kjøres bare av tolken i denne driveren), og vekst gir ulik minnestørrelse fordi fuzz-kjøreren ikke gir rom. Vekst dekkes av korpusdriveren, som har vekstkrok (D52).
- **Bare ca. 7 % av bytemutantene validerer**, så det fôret er tynt alene. Derfor generatoren, som når koderen hver gang. Bytemutantene beholdes fordi de treffer strukturelle feil (LEB-lengder, seksjonsrammer) som generatoren aldri lager.
- **Generatoren dekker ikke minne eller kontrollflyt:** den bygger rette programmer av numeriske opkoder. Minne, `br_table`, `call_indirect` og rammeverket rundt dem er dekket av korpusdriveren og `emu`-testene, ikke av generatoren.

## V7 – x86-64-backenden (oppgave 3, ferdig)
Begge backends koder hele MVP-instruksjonssettet korpuset bruker: heltall, flyttall i begge bredder (D50, D54), alle konverteringene (D53, D55), `copysign`, `ceil`/`floor`/`trunc`/`nearest`, `clz`/`ctz`/`popcnt`, `select` med flyttall, fortegnsutvidelsene, `call_indirect` (D47) og `memory.grow` gjennom vekstkroken (D52). Det som gjenstår er grenser, ikke hull:
- **Vertsflyttall:** en vertsfunksjon kan ikke gi flyttall og ikke mer enn ett resultat (D51). Det holder for `api/*.vapi` i dag, men må utvides hvis kontrakten får en funksjon som returnerer flere verdier
- **Mange argumenter:** flere enn seks resultater i ett kall avvises. På ARM64 går den sjuende og senere argumentet av hver klasse på stakken (D61), mens x86-64 fortsatt legger alle argumentene der – porten til samme kallkonvensjon gjenstår
- **Vekst:** `memory.grow` krever at verten installerer en vekstkrok i instansord 7 (D52). Uten den får modulen -1, så en modul som vokser minnet trenger en vert som støtter det
- **Ytelse, ikke riktighet:** flyttall går via rammen med to skrapregistre (D50); hver operasjon koster to `movsd` ekstra. En allokator med SSE-registre er optimalisering for senere

## V8 – verktøy
- **`varde pkg` pakker én fil.** `import` fra en annen pakke kompileres ikke ennå, så manifestet beskriver én enhet og `varde.lock` har ingen avhengighetsgraf. `varde pkg --check` sammenligner låsefilen med en ny bygging (kilde, manifest og modul), så en utdatert låsefil avvises; selve grafen er utsatt til V9 (D65).
- **Hot reload eier modulbyttene.** `App` bruker `Instance::from_owned`, som holder en `Box<[u8]>` så lenge instansen lever. `Box::leak` er borte, og `ownership::repeated_reloads_do_not_grow_the_heap` måler at 50 reloads ikke vokser heapen. `unsafe` står i én funksjon i `varde-wasm` med en skriftlig invariant (blokken flytter seg ikke, er privat og slippes sist).
- **Hot reload krever lik datalayout og lik closure-tabell.** `App::reload` avviser en modul der data-segmentene slutter på et annet offset, der antallet globale verdier er ulikt, der minnet har en annen størrelse, eller der antallet funksjoner eller tabellengden er endret. En lengre tekststreng eller en ny hendelses-closure gir dermed avslag; appen må startes på nytt. Å migrere tilstanden til en ny layout er ikke gjort.
- **Closure-identitet er et fingeravtrykk per tabellplass (V8.3, D67–D68).** Hver plass har `layout`, `code` og `transient` i `varde.closures`, også plasser med funksjonsverdier og drop-funksjoner. `code` er en kanonisk koding av signatur, resultater, locals og instruksjoner, og følger direkte kall; det er ikke `Debug`. Metadata har versjon 1, og verten krever én oppføring per tabellplass. Reload sammenligner alle ikke-transiente plasser og avviser bytte, fjerning, tilføying og endret kropp.
- **Bare hendelsesbehandlere er transiente.** Flagget settes når en closure loweres som handler i en `vis`-blokk, ikke for enhver closure i `vis`. En closure som lages i `vis` og lagres gjennom et kall, kontrolleres derfor. En closure som lages inne i en handler og lagres i tilstand, er også kontrollert. Det som gjenstår, er en closure som escapes gjennom en vertsoperasjon eller melding; meldinger kan ikke bære closures (E1020), så veien er stengt av språkregelen, ikke av en egen analyse.
- **Indirekte kall følges ikke i `code_fingerprint`.** Direkte kall gjør det. Hver tabellplass kontrolleres for seg, så en closure som kaller en funksjonsverdi i tilstand, treffer den plassen som også kontrolleres. En fremmed modul som bygger sin egen indirekte tabell er utenfor kontrakten.
- **Callback-nummeret er bilde-spesifikt (V8.5, D70).** `render` øker en 32-bit `generation`-global, og bildet sendes som egen parameter i `ui_begin` og `ui_event`. Callback-tallet er `indeks * 4 + hendelse`. `ui_event` ignorerer nummer fra et eldre bilde, så en hendelse som venter på et gammelt tre kan ikke treffe en annen handler. Telleren går rundt etter 2³¹ bilder; det er dokumentert og ikke testet (testen stopper ved 256). Verten skal uansett forkaste hendelser fra et bilde som er borte.
- **Globale typer og importer sammenlignes ved reload (V8.4, testet i V8.5).** `set_globals` kopierer etter posisjon, så `reload` krever samme type og mutabilitet for hver global, og samme modul, navn, parametre og resultater for hver importert funksjon. Ti fixturtester i `reload_shape.rs` kjører den ekte reload-veien med moduler bygget av `varde_ir` + `varde_wasmgen`, fordi Varde-kilden ikke kan produsere tilfellet.
- **En trap i `render` under reload er testet for observert tilstand (V8.5).** Den gamle appens tre, tilstand og callbacker står urørt, og `live()` er uendret. At den nye instansens allokeringer frigjøres følger av Rust-eierskap (`Drop`), men måles ikke som allokeringstall.
- **FNV-1a er ikke kryptografisk.** En tilfeldig kollisjon i begge felt er omtrent 2⁻⁶⁴; en målrettet kollisjon krever betydelig regnekraft og gir bare appens eier ny closure-kode i egen sandkasse. Fingeravtrykket er en endringsdetektor, ikke en identitet. Metadataversjonen gjør et fremtidig sterkere fingeravtrykk trygt å innføre.
- **Språkserveren synkroniserer fullt.** `change: 1` sender hele teksten ved hver endring. Hover, `prepareRename`/`rename` og medlemsfullføring etter `.` er på plass, men bare for én åpen fil: omdøping gir endringer i dokumentet den ble bedt om, ikke i andre filer. Medlemsfullføring krever en enkel typeannotasjon (`let p: Punkt`), ikke inferens, og `self.` er ikke dekket. Semantiske tokens og kodehandlinger mangler.
- **Fullføring viser hele filens deklarasjoner i skop**, ikke bare dem som er synlige gjennom moduler. Importerte navn vises som modulnavn, ikke som medlemmer. Etter en `.` vises bare medlemmer av mottakerens deklarerte type.
- **x86-64-kallkonvensjonen** er fortsatt stakkbasert (D61 gjelder ARM64). Planen for å bytte den står i D66; ingen kode er endret, og benchmarkgaten er urørt.

## V9 – selvhosting

- **Kun kompilatorkjernen er en WASM-modul.** `crates/varde-selfhost` eksporterer `varde_compile` og bufferne, ikke `--unit`, `pkg`, `fmt` eller `lsp`. Tindr får kilde inn og modul ut; resten er vertsverktøy.
- **4 MiB kildegrense** i inputbufferen. Større filer avvises med status 2. Grensen er valgt for å holde modulminnet lite; den kan heves hvis Tindr trenger det.
- **`random_get` er en WASI-import** som Rusts `HashMap` kaller. Testverten gir deterministiske bytes; en vert som ikke implementerer den, får en felle. Ingen annen WASI-funksjon kalles i denne løypa.
- **Ingen full bootstrap.** Kompilatoren er Rust og kompilerer ikke sin egen kilde. V9 beviser at den kjører på `varde-wasm` og bygger Varde-korpuset byte-identisk. V10-planen (D73–D75, `docs/analysis/v10-selfhost.md`) beskriver hvordan en Varde-skrevet kompilator skal bygges og bevises; bare V10.1a og V10.2 er implementert så langt.
- **Pakkeavhengigheter mangler fortsatt.** D65-modellen er ikke implementert; `varde pkg` pakker én fil uten avhengighetsgraf.
- **Diagnostikk fra modulen er engelsk.** Norsk velges i CLI-en med `--lang no`/`VARDE_LANG=no`; modulens ABI har ingen språkparameter.

## V10 – full selvhosting (delvis implementert)

- **Kompilatorlogikken er fortsatt for det meste Rust.** Lexeren er flyttet til `compiler/lexer.varde` i V10.2, men parser, typesjekk, IR og kodegenerering er ca. 28 200 linjer Rust. V10.1–V10.8 i `docs/milestones/v10.md` flytter resten gradvis.
- **Byte-I/O er komplett (V10.1).** `File.skrivBytes([UInt8])`, `File.lesBytes(forskyvning:antall:)` og `String.fraBytes` (UTF-8-validert, nil ved ugyldig) er implementert og testet med NUL, ugyldig UTF-8, gyldig `æ` og tom fil. `File.skriv` tar fortsatt tekst.
- **Kompilator-ABI-en finnes, men ingen Varde-kompilator.** En `kompilator`-enhet genererer V9-eksportene rundt en stateless `kompilere(String) -> Kompileringsresultat` (D78; `-> [UInt8]` godtas til V10.5); ABI-en er testet med identitetsfunksjoner. Lexeren er Varde (V10.2), men parseren, typesjekken og backenden er fortsatt Rust (V10.3–V10.6). Akseptansen «en Varde-kompilator bygger hello» er derfor ikke oppfylt.
- **Flerfilspakker er et fundament.** `.varde`-filer oppdages deterministisk og kompileres sammen med sjekket importgraf. Samme-pakke-moduler deler navnerom; importaliaser og pakker utenfor roten er ikke støttet og avvises. Kildekartet peker på riktig fil for kompilatorfeil, men importer fjernes linjevis, ikke via AST-spenn.
- **Symboltabellen i `varde-types` er deterministisk, ikke hele kompilatoren.** `Env` bruker sorterte `BTreeMap` med test for store sett og skyggelegging. Varde-ordbøker er fortsatt lister med lineært oppslag, og den Varde-skrevne typesjekken i V10.4 må velge en egen deterministisk tabell.
- **Bootstrap finnes ikke.** `just bootstrap`, stage1/2/3 og fixed point `stage2 == stage3` er planlagt i V10.7–V10.8. Ingen self-hosting skal erklæres før det er bevist.
- **V10.1-akseptansen er blokkert.** ABI-en har nå en kompilatorfeilstatus (1) og en strukturelt verifisert `Kompileringsresultat` (D78); `throws`, `async` og prelude-`Result` avvises. Det finnes ingen Varde-parser eller backend å kalle. En ekte hello-gate krever V10.1b etter V10.2–V10.5; den er ikke flyttet eller svekket (D76).

- **V10.2-lexeren lagrer tall som skrivemåte.** `TokenKind.heltall`/`flyttall` bærer normalisert literalskrivemåte (uten `_`), ikke en parset `u64`/`f64`. Differensialtesten sammenligner derfor skrivemåten. Heltallsoverflyt gir E0008, men flyttallsoverflyt E0006 krever `f64`-avrunding og er ikke implementert. V10.3 må parse verdien og avvise flyttall over `f64::MAX` (D77).
- **V10.2-fuzzen er ikke dekningsstyrt.** Den bruker et fast basseng på 56 biter og 1 000 faste frø. Den beviser stabilitet, spenninvarianter og determinisme, ikke at alle lexerens grener er nådd. Utvides hvis V10.3–V10.5 får behov for dekningsstyrt fuzz.
- **V10.2-diagnostikkatalogen er duplisert.** `compiler/diagnostics.varde` gjentar kodene fra `crates/varde-syntax/src/messages.rs` manuelt. Nye koder må legges inn begge steder; testen dekker alle kodene V10.2 bruker.
- **V10.2-korpuset er tregt å kjøre.** Hele korpuset ligger i én generert Varde-`main` og tar ca. 106 s på `varde-wasm`. Det er en testkostnad, ikke en lexerytelse; hvis CI-tiden blir et problem, må driveren deles i batcher uten å redusere dekningen.
- **AOT: shrink-wrapping er bare «tidlig utgang», og bare ARM64 (D80).** Funksjoner med kall får en frameless blad-sti når entry-blokken er en kort ren prefiks som ender i `br_if` mot en ren kjede med `return`; vilkårlig shrink-wrapping (live-range-splitting) er ikke gjort. x86-64 har ingen flyktige registre og ingen frameless funksjoner (D66, D41: kan ikke måles her). Kall med flere enn seks verdier avvises fortsatt av AOT (kan bare gjøres fra verten).
- **AOT: en frameless funksjon kan returnere et `i32` med skitten øvre halvdel (D81).** Verten leser `x0` som `i32`, og alle forbrukere i AOT-koden nullstiller selv. En vert som leser hele `x0` som `u64` for et `i32`-resultat må maskere.
- **x86-64: ingen tid målt for D82 (D41).** Registerargumenter og de fire flyktige registrene er bevist riktige i emulatoren, spesifikasjonskorpuset og kjøreprogrammene, men det finnes ingen x86-64-måling. Gevinst og eventuelle ekstra spill (9 → 5 callee-saved registre) er ukjent.
- **x86-64: justeringen er bevist bare i emulatoren (D84).** Eksterne kall justerer `rsp` dynamisk og emulatoren sjekker det, men det er ikke prøvd mot en ekte x86-64-vert, og emulatoren sjekker ikke andre krav (flaggene, `rax` for variadiske kall). Kostnad: fem instruksjoner (30 byte) per eksternt kall, ikke målt (D41).
- **x86-64: flere enn tre resultater i registre (eldre).** Resultat 4–6 går i `rsi`, `rdi`, `r8`. Etter D82 er de ikke lenger lagret i prologen, så en callee som har ett av dem som hjem overskriver ikke resultatet i epilogen lenger; ikke testet med funksjoner som returnerer fire eller flere verdier.
- **x86-64: indirekte kall passerer tunken (D82).** Tabellen holder eksterne adresser; en `call_indirect` betaler ett ekstra `call`/`ret`. En intern tabell er et mulig senere valg, men endrer hva Tindr må gi `runtime::layout`.
- **x86-64: tunken er ikke verifisert mot Tindrs egen inngang (D82).** Stakkkonvensjonen utad er den emulatoren og `docs/FOR-TINDR.md` beskriver; Tindrs kode har ikke vært tilgjengelig.
- **x86-64 er aldri kjørt nativt (D85).** Alle x86-64-egenskaper (registerkonvensjon, `r10`, stakkjustering, trap og stakkgrense) er bevist i vår emulator og dekodet av LLVM, men ingen x86-64-instruksjon fra Varde er kjørt på en CPU. `tests/native_x86.rs` (8 tester) er bygget og vises som ignorert på arm64. Den er heller ikke kjørt noe sted, så den kan selv ha feil. Kjør `just x86-native` på en x86-64 Linux- eller Intel-Mac-maskin; på Apple Silicon kreves Rosetta 2 (administratorrettigheter) og `rustup target add x86_64-apple-darwin`, og resultatet er da oversatt, ikke nativ maskinvare.
- **x86-64-dekodingstestene krever clang og llvm-objdump (D85).** `just x86-static` er en del av `just ci` og feiler på en maskin uten dem.

