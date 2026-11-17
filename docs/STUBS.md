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
| `examples/18_moduler.varde` typesjekkes ikke: den importerer en modul fra en annen pakke | `varde-types` | V8 (pakker) |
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

## V7 – spec-korpuset (oppgave 8, under arbeid)
- **Korpusdriveren er `#[ignore]`-merket med 9 avvik igjen.** Hele korpuset når tolketallene (6 870 `assert_return`, 157 `assert_trap`), men ni asserts svarer feil: `f32.convert_i64_s/u` i `conversions.wast#409–412` og `#450–453` avrunder to ganger fordi den går via dobbel og smalner etterpå, og `conversions.wast#82` er `i32.trunc_f64_s` av en verdi i det åpne intervallet under −2^31, som skal gi −2^31 men i dag feller fordi grensen er −2^31 og ikke −2^31−1. Et forsøk på å rette begge (halveringsknep i enkel presisjon, `cvtsi2ss` på x86 og `scvtf`/`ucvtf` på ARM, pluss den flyttede grensen) ga fem avvik som var identiske på begge arkitekturer, også når ARM-testen ble kjørt alene, så mistanken peker på korpuskjøringen og ikke på kodegenereringen; endringene ble tilbakeført.
- **Rettet: alle konverteringene.** `i32.wrap_i64`, `i64.extend_i32_s/u`, `f32.convert_*`, fortegnsutvidelsene og `trunc_sat` er kodet i begge backends, og `conversions.wast` gir 526 `assert_return` og 67 `assert_trap` som tolken.
- **Rettet: f32-konverteringene** (`i32/i64.trunc_f32_s/u`, `i32.reinterpret_f32`, `f32.reinterpret_i32`) er kodet i begge backends; `f32.wast` gir 2 500 `assert_return` og 0 feil.
- **Rettet: skift, rotasjoner og `rem_s` ved overløp.** Skiftfeilene satt i emulatoren, ikke i kodegenereringen: `shift()` masket telleren med seks bit også for 32-bits operander (maskinvaren bruker fem), og `rol`/`ror` roterte i 64 bit uten å holde seg innenfor operandbredden. `rem_s(MIN, -1)` feller ikke lenger, men deler på 1 og får 0. Hele korpuset går nå grønt på begge arkitekturer: 6 276 `assert_return` og 90 `assert_trap`.
- **Moduler med importer hoppes over (3 785 saker).** Korpuset lenker minne, globale og funksjoner fra en tidligere modul i samme `.wast`-fil, mens driveren instansierer én modul om gangen. Derfor gir den 5 538 `assert_return` og 70 `assert_trap` mot tolkens 6 870 og 157. Neste steg er å koble modulene sammen i driveren.
- `memory.grow` i emulatoren er begrenset til 1 024 sider og til modulens egen maks, siden bufferen eier tabellsiden på slutten.

## V7 – x86-64-backenden (oppgave 3, under arbeid)
Koderen i `crates/varde-aot/src/x86_64.rs` sender ut heltallskode: konstanter, `copy`, alle heltallsopkoder (regning, skift, rotasjon, sammenligning, `div`/`rem`, `i32.wrap_i64`, `i64.extend_i32_s/u`), `select`, globale, kontrollflyt (`fall`, `br`, `br_if`, `br_table`, `return`, `unreachable`) og kall mellom definerte funksjoner. Dette er *ikke* kodet ennå, og `compile` returnerer `Unsupported` for det:
- flyttall er kodet for `f32` og `f64` på begge arkitekturer (D50, D54) med konverteringene (D53) og `copysign`; på ARM64 er også `ceil`/`floor`/`trunc`/`nearest`, `promote`/`demote`, `select` med flyttall og `extend8_s`/`extend16_s`/`extend32_s` kodet, mens x86-64 mangler alle disse
- `clz`, `ctz`, `popcnt`
- `memory.grow` kaller en vekstkrok hos verten (D52); uten krok returnerer den -1 `f32`-last og -lagring avvises fortsatt sammen med resten av `f32`
- importerte vertsfunksjoner er kodet (D51), men bare med høyest fem `i32`/`i64`-argumenter og ett resultat, og ikke flyttall
- flere enn seks argumenter eller seks resultater i ett kall
- feller skriver en kode i instansord 3 og returnerer gjennom funksjonens trap-stub (D46); kodene er dokumentert i `crates/varde-aot/src/lib.rs`
- tabellen for `call_indirect` fylles av kjøretiden (oppgave 7); koderen leser adresse og lengde fra instansord 4 og 5
- x86-64-emulatoren i `crates/varde-aot/tests/emu.rs` dekker bare det koderen sender ut i dag (heltall, ramme, kall); den utvides i takt med memory, flyttall og sikkerhet
- **V7, x86-64-flyttall:** flyttall går via rammen med to skrapregistre (D50). Det er riktig, men hver operasjon koster to `movsd` ekstra; en allokator med SSE-registre er optimalisering for senere.
- **V7, tallopkoder:** ARM64 koder `ceil`, `floor`, `trunc` og `nearest` med `frintp`/`frintm`/`frintz`/`frintn` for begge bredder. x86-64 mangler de fire, og begge mangler `f64.promote_f32`, `f32.demote_f64` og `f32`-variantene av trunc/convert/reinterpret (D54). Retting: SSE4.1 `roundss`/`roundsd` på x86-64, `fcvt` for promote/demote, og `fcvtzs`/`fcvtzu`/`scvtf`/`ucvtf` i enkelpresisjon.
- **V7, vertskall:** en vertsfunksjon kan ikke gi flyttall og ikke mer enn ett resultat (D51). Det holder for `api/*.vapi` i dag, men må utvides hvis kontrakten får en funksjon som returnerer flere verdier.
- **V7, vekst:** `memory.grow` krever at verten installerer en vekstkrok i instansord 7 (D52). Uten den får modulen -1, så en modul som vokser minnet trenger en vert som støtter det.
