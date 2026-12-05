<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# AOT: caller-saved registre og shrink-wrapping (D80)

Dette dokumentet er designet som ble skrevet **før** registerfordeleren ble endret. Det bygger på evidens, ikke på forklaringen fra D79.

## 1. Evidens om årsaken
Kodegen for `tree` (`recursion`-kjernen) på ARM64, før endringen: 56 ord, prologen lagrer `x29/x30` og seks callee-saved registre (`x19`–`x24`, tre `stp`), sjekker stakkgrensen og flytter parametrene til `w19`/`w20`. Epilogen er like lang. Halvparten av de 32 765 kallene er blad (`2i > n`), og de gjør all den jobben for å returnere `i`.

Eksperiment (ikke committet): en håndskrevet frameless blad-sti ble lagt foran den genererte koden (`lsl w9,w0,#1; cmp w9,w1; b.ls slow; ret`, og `bl`-ene pekte på den nye starten). Resultat, fem runder, beste av 30: **49,3 µs → 35,1 µs** (−29 %), med identisk resultat. Det bekrefter at lagringen/hentingen av callee-saved registre i bladkallene er den dominerende kostnaden, og at antall instruksjoner ikke er det (D79 fjernet sju instruksjoner for 1 µs). Tallet er også taket for en ren blad-sti: 1,32x og 1,55x mot Rusts trege og raske modus.

Det som *ikke* er bevist: at forklaringen er store-to-load-forwarding. Målingene er forenlige med den, men eksperimentet skiller ikke den fra «mer minnetrafikk per kall».

Hvorfor LLVM klarer det: shrink-wrapping flytter lagringene til stien som trenger dem, og verdier uten kall over seg ligger i caller-saved registre.

## 2. Nå-tilstand
- `regalloc.rs`: lineær skanning over intervaller som er konservativt utvidet over blokkgrenser. Ni heltallsregistre, alle callee-saved (`x19`–`x27`); `x0`–`x5` er argument/resultat og ikke allokerbare; `x9`–`x13` er skrapregistre; `x28` er instansen.
- Alle brukte callee-saved registre lagres i prologen og hentes i hver epilog (`saved`). Prologen står alltid først, med stakkgrensesjekk.
- Kall (`Op::Call`, `Op::CallIndirect`, `Op::MemoryGrow` som kaller en vertsfunksjon) rører bare `x0`–`x17` og callee-saved registre vi selv har lagret, så allokeringen kan se bort fra kall.
- x86-64 bruker samme fordeler med bare callee-saved registre og stakken for argumenter (D66).

## 3. Design
### 3.1 Registerklasser (ARM64)
Fem nye **flyktige** (caller-saved) heltallsregistre: `x6`, `x7`, `x8`, `x14`, `x15`. Jeg har sjekket at ingenting i backenden bruker dem (`ARG_REGS` er `x0`–`x5`, `HOST_ARGS` er `x1`–`x5`, skrap er `x9`–`x13`). `x16`/`x17`/`x18` brukes ikke (plattformregistre). Flyttall røres ikke: `d6`–`d19` er fortsatt callee-saved i vår konvensjon.

Et intervall **krysser et kall** hvis en kallposisjon `p` ligger strengt inne i det (`start < p < end`). Kall er nøyaktig `Op::Call`, `Op::CallIndirect` og `Op::MemoryGrow`; det er alle steder backenden emitterer `bl`/`blr`. Intervallene er allerede konservative over blokkgrenser, så en verdi som er levende over et kall i CFG-en har alltid kallet inne i intervallet (også løkkebårne verdier, fordi `live_in`/`live_out` utvider intervallet). Konservativt feil retning er trygt: et intervall uten faktisk kryssing kan bare få et callee-saved register.

Prioritet i den lineære skanningen: et intervall som krysser et kall kan bare få callee-saved register (eller slot). Et intervall som ikke gjør det prøver flyktig pool først, så callee-saved. Utkastelse (spill av intervallet som slutter sist) skjer bare blant intervaller i en pool det nye intervallet kan bruke. Med null flyktige registre (x86-64) er algoritmen uendret og gir identisk allokering.

### 3.2 Frameless blad
En funksjon uten kallinstruksjoner, uten callee-saved registre i bruk, uten spillslots og uten stakkargumenter trenger ingen ramme: ingen `stp x29,x30`, ingen `sp`-justering, ingen stakkgrensesjekk (`sp` flyttes aldri, og et blad kan ikke rekursere), og `ret` er hele epilogen. Feller går til en `ret`-stub.

### 3.3 Shrink-wrapping som tidlig utgang (spekulativ blad-sti)
Å flytte lagringene mot en vilkårlig dominator krever live-range-splitting (verdien `left` i `tree` beregnes i entry-blokken og lever over første kall, så den må være callee-saved, men entry-blokken må kjøre uten ramme). Jeg har valgt en enklere og lettere å bevise form:

For en funksjon som har kall et sted, og hvis entry-blokk `E0` er rene instruksjoner som ender i `br_if` der én side `X` er en kort kjede av rene blokker som ender i `return`:
1. Lag en **kopi** `E'` av `E0` og kjeden `X'` med nye virtuelle registre. `E'` får egne parametere (ABI-ens) og ender i `br_if c' → X' | S`.
2. `S` er en ny tom blokk som ender i `br E0(args = parametrene til E')`. `E0` er ikke lenger entry; den får parametrene sine over kanten.
3. **Rammen settes opp i starten av `S`**: lagre `x29/x30`, justér `sp`, lagre callee-saved, sjekk stakkgrensen, og først deretter kopieres argumentene inn i `E0`s (callee-saved) parametere.

Korrekthet: `E'` og `X'` har bare rene instruksjoner (ingen lagring, kall, feil, global skriving), så å kjøre dem og så forkaste resultatet, og la `E0` gjøre det samme arbeidet på nytt, er ikke observerbart. Den vanlige stien er uendret. Hvis `X'` velges, returneres resultatet fra en frameless region som ikke har rørt noe callee-saved register.

Regionen `R0 = {E', X'-kjeden}` er **frameless**; alt annet (`S` og nedstrøms) er **innrammet**. Etter allokering sjekkes at hver virtuell register som R0 definerer eller bruker (inkludert parameterne som `S` leser) har fått et flyktig register og ingen slot. Ellers forkastes delingen og funksjonen kompileres som før (ingen delvis tilstand).

Hvorfor kopi i stedet for flytting: ingen verdier må flyttes mellom registerklasser, ingen live-range-splitting, ingen endring av SSA-lignende invarianter i resten av IR-en, og delingen kan forkastes uten spor.

### 3.4 Flere returveier, flere kall, rekursjon
- Returer i R0 bruker den frameless epilogen (`ret`); returer i innrammet region bruker den fulle. Backenden velger per blokk (`framed` i `Ctx`).
- Flere kall og betingede kall påvirker ikke delingen: alt etter `S` er den eksisterende koden, med den eneste forskjellen at flyktige registre aldri holder en verdi over et kall.
- Rekursive kall: `bl` til funksjonens egen start treffer nå den frameless inngangen.
- Feller: R0 har ingen instruksjoner som kan felle. I et frameless blad (3.2) går feller til en `ret`-stub; i innrammede funksjoner går de til den fulle epilogen som før. Stakkoverflyt-sjekken står uendret rett etter lagringene i den innrammede regionen.

### 3.5 Stakkjustering og ABI
`sp` er 16-bytes justert hele veien: rammen er et multiplum av 16 (uendret formel), og R0 rører ikke `sp`. Resultatregistrene `x0`–`x5` skrives før epilogen hentet callee-saved registre (uendret). Argumentene ligger i `x0`–`x5` ved inngang; R0 leser dem uten å skrive dem, og flyttingen til flyktige registre gjøres før `S` (ingenting i oppsettet av rammen rører `x6`–`x8`/`x14`/`x15`).

### 3.6 ARM64 mot x86-64
Endringen er ARM64-spesifikk: den nye poolen og delingen ligger i `aarch64.rs`/en ny `shrink.rs`, og `regalloc.rs` får en parameter som x86-64 setter til 0. x86-64 får ingen nye registre og ingen frameless funksjoner; semantikken og testene er uendret. At x86-64 ikke er optimalisert er en kjent begrensning (D66, D41: den kan ikke måles her).

## 4. Hva som kan gå galt (og testes)
1. En verdi i et flyktig register overlever et kall → feil resultat. Test: verdier levende over ett, flere, nestede og betingede kall, og rekursive.
2. Lagrede callee-saved registre hentes ikke på alle utganger → ødelagt kaller. Test: kaller beholder verdier i callee-saved registre over kall til funksjoner med høyt registertrykk.
3. Delingen kopierer en instruksjon med sideeffekt. Test: strukturtest og en funksjon der entry-blokken har en feilende (div) instruksjon, som ikke skal kopieres.
4. Spill i R0. Test: registertrykk; delingen må forkastes og resultatet være riktig.
5. Feil stakkjustering. Test: strukturtest av prologen (`sub sp` med multiplum av 16) og kjøring med stakkargumenter (flere enn seks parametere).
6. Frameless blad som likevel trenger ramme (spill, stakkargument). Test: ARM64-spesifikasjonskorpuset og fuzz-testene kjører alle funksjoner gjennom begge veier.

## 5. Måling
Samme metodikk som i `e9b655e`: oppvarming, 2 ms-utvalg, `black_box`. Rapport med 20 kjøringer per tilstand (median, spredning), i tillegg statiske tall: antall ord, lagringer/hentinger av callee-saved registre, spill. 2x-terskelen røres ikke.

## 6. Avvik fra designet under implementeringen
Se `docs/reports/aot-shrink-wrap.md` for tall. Tre ting ble annerledes enn skissert:
1. **Kallregelen** måtte skjerpes: en verdi definert før en blokks første instruksjon (en parameter) krysser et kall som *er* den første instruksjonen. `start < p` var feil; riktig regel er `start <= p`, bortsett fra når kallet selv definerer verdien.
2. **Stakkgrensesjekken** ble beholdt i frameless kode (4 → 3 instruksjoner med `cmp sp, x12`), fordi en funksjon ikke skal trappe ulikt avhengig av om optimalisereren fjernet rammen.
3. **Parametrene til den frameless inngangen** blir i `x0`–`x5` (ikke flyttet til flyktige registre), kopier i kopien blir alias, og kanter med flere argumenter bruker parallell registerflytting i stedet for stakken. Uten dette ga delingen 64 µs, altså verre enn før.
