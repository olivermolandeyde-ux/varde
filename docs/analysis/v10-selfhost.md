<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# V10-analyse – full selvhosting

**Konklusjon: full selvhosting er ikke oppnådd, og V10 kan ikke fullføres i én milepæl.** I dag finnes ingen kompilatorlogikk i Varde. Kompilatoren er ca. 28 200 linjer Rust (frontend, IR, backend og driver), og V9 beviser bare at den Rust-bygde kompilatoren kjører på `varde-wasm`. V10 deles derfor i V10.1–V10.8 med en avhengighetsrekkefølge og navngitte akseptansetester. V10.1-infrastrukturen er levert, men V10.1-akseptansen er blokkert av V10.2–V10.5 (D76); V9-taggen er urørt.

## 1. Metode

- LOC per krate og største filer (`wc -l`, `find`).
- Lesing av `docs/spec.md` (§9–§15), `docs/STUBS.md`, `docs/decisions.md` D65/D71/D72, V9-rapporten og `crates/varde-selfhost`.
- Inspeksjon av kompilatorens inngangspunkter (`compile`, `compile_unit`, `compile_module`), `varde_ir::lower`, `varde_wasmgen::emit`, eksportmekanismen i `lower.rs`/`lower_ui.rs`/`lower_service.rs`, og vertskontrakten (`api/files.vapi`, `std/tindr.varde`).
- Inspeksjon av V9-testene (`crates/varde-cli/tests/selfhost.rs`, `reload_shape.rs`) og CI-oppskriften.

## 2. Dagens arkitektur

| Krate | Rolle | Rust-LOC (src) | I Varde i dag |
|---|---|---:|---|
| `varde-syntax` | lexer, parser, AST, fmt, feilkatalog, `.vapi` | 5 355 | nei |
| `varde-types` | navn, inferens, generics, capabilities, blokkering, dekningssjekk | 5 582 | nei |
| `varde-ir` | lavering, runtime-hjelpere, UI/async/tjeneste, optimalisering | 14 699 | nei |
| `varde-wasmgen` | IR → WASM-bytes | 429 | nei |
| `varde-cli` | drivere, pakker, LSP, JSON | 2 137 | nei |
| `varde-selfhost` | Rust-kompilatoren som `wasm32-wasip1` med minne-ABI | 95 | nei |
| `varde-wasm` | egen dekoder/validator/tolk | 3 713 | nei (bevisst: `no_std` Rust for Tindr) |
| `varde-aot` | x86-64/ARM64 | 6 046 | nei (bevisst) |
| `varde-host-mock` | testvert | 1 611 | nei (bevisst) |
| `varde-rt` | kontraktskonstanter, layout | 58 | nei (bevisst) |
| **Kompilatorlogikk** | syntax + types + ir + wasmgen + driver | **28 202** | **0** |

Varde-kode i repoet: `std/prelude.varde` (163 linjer), `std/tindr.varde` (153), 22 eksempler og app-malen. Ingen av dem er en kompilator. Standardbiblioteket er skrevet i Varde, men mye av det er `@builtin`-erklæringer som Rust/runtime fyller.

## 3. Hva V9 faktisk beviser

`crates/varde-selfhost` er en Rust-`cdylib` for `wasm32-wasip1`. Den eksporterer `varde_input_ptr`, `varde_input_capacity`, `varde_compile`, `varde_result_ptr`, `varde_result_len`, `varde_error_ptr` og `varde_error_len`. Testen laster modulen på `varde-wasm`, skriver kilde i bufferen, kaller `varde_compile` og sammenligner med den native kompilatoren for 15 eksempler.

Det er **ikke** en Varde-kompilator: hele lexingen, parsingen, typesjekken, IR-en og kodegenereringen skjer i Rust-koden som er kompilert til WASM. V9-ABI-en kan gjenbrukes som mål for V10, men den er ikke tilgjengelig fra Varde-språket.

## 4. Hva som må flyttes til Varde

Kompilatorlogikken som skal skrives i Varde:

1. lexer med UTF-8, interpolasjon, nøstede kommentarer, norsk/engelsk modus og posisjoner;
2. parser med feilgjenoppretting og hele AST-en;
3. navneoppslag og typesjekk, inkludert generics, Optional/Result, enum + `match`, dekningssjekk, capabilities, blokkering og async/try;
4. lavering til en IR eller direkte til WASM, med runtime-semantikk for referansetelling, strenger, lister, ordbøker, structs/klasser, enums, closures og protokoller;
5. kodegenerering til WASM, med eksportene `main`, `start`, `render`, `ui_event`, `gate_message`, `alloc`, `resume` og den nye kompilator-ABI-en;
6. app/`vis`/`@tilstand`, tjenester med meldinger/supervisjon og async/await, fordi V9-eksemplene fortsatt skal virke;
7. diagnostikk med kode, linje/kolonne, norsk/engelsk og forslag.

Rust beholdes bevisst for: `varde-wasm` (motor), `varde-aot` (native backends), `varde-host-mock` (testvert), `varde-rt` (layout), CLI/pakking/LSP og bootstrap-harnesset. Det er plattform- og vertsarbeid, ikke kompilatorlogikk. Kravet er at den Varde-skrevne kompilatoren ikke kaller Rust-kompilatoren for å gjøre hovedarbeidet.

## 5. Blokkere som må løses før kompilatoren kan skrives

### 5.1 Binær I/O fra Varde
Kontrakten har `file_read`/`file_write` med peker og lengde (`api/files.vapi`), men Varde-tilgangen er tekstbasert: `File.skriv(tekst: String)` og `File.lesAlt() -> String`. En WASM-modul inneholder vilkårlige bytes, også ugyldig UTF-8, så en Varde-kompilator kan ikke skrive resultatet med dagens API. `String.bytes() -> [UInt8]` finnes, men det motsatte mangler.

**Status (V10.1, komplett):** `File.skrivBytes([UInt8])`, `File.lesBytes(forskyvning:antall:)` og `String.fraBytes` er implementert i `std/`, `lower_ui.rs`, `lower.rs` og `rt.rs` (`rt_bytes_pack`, `rt_bytes_unpack`, `rt_utf8_valid`). Testene i `byte_files.rs` og `byte_io.rs` dekker byte-for-byte-rundtur, NUL, ugyldig UTF-8, gyldig `æ` og tom fil. `Dir.opprettBytes` er ikke nødvendig for bootstrap og gjenstår som mulig utvidelse. Kontraktens `file_read`/`file_write` er bytebaserte, så kontraktsversjonen er fortsatt 0.8.

### 5.2 Kompilator-ABI i språket
Varde kan ikke eksportere en vilkårlig funksjon. `main`, `app` og `tjeneste` er de eneste enhetene, og eksportene genereres av laveringen. En Varde-kompilator må kunne kalles av bootstrap-harnesset og av Tindr på samme måte som V9-modulen.

**Status (V10.1, ABI):** enheten `kompilator Navn { fn kompilere(kilde: String) -> [UInt8] ... }` er additiv og genererer V9-navnene (`varde_input_ptr`, `varde_input_capacity`, `varde_compile`, resultat/feil). Funksjonene er stateless. ABI-en er testet med en identitetsfunksjon, ugyldig UTF-8 og for stor input; den er en transport, ikke en kompilator. Diagnostikk fra selve kompilatoren er ikke definert ennå. **Oppdatert (D78):** `kompilere` kan i tillegg returnere en strukturelt verifisert `enum Kompileringsresultat { ok([UInt8]) feil(String) }`; `ok` gir status 0, `feil` status 1 med teksten i feilbufferen (ABI-et overfører teksten uendret; formatet `Diagnostic::report` er et V10.5-krav og håndheves ikke her), og `throws`/`async`/prelude-`Result` avvises. `-> [UInt8]` godtas til V10.5.

### 5.3 Flere filer og moduler
Kompilatoren blir for stor for én fil. `import` fra en annen pakke kompileres ikke (STUBS), og pakkeavhengighetsgrafen fra D65 mangler. Selv samme-pakke-moduler er ikke implementert i kompilatoren.

**Status (V10.1, fundament):** `varde_cli::package` finner `.varde`-filer, sjekker samme-pakke-importene og sykler, og kompilerer filene sammen med deterministisk rekkefølge. Tverrfil-navneoppslag virker fordi samme-pakke-moduler deler navnerom; prefiksimport (`import pakke.modul`) godtas når `pakke` er rotmappen. Full D65-pakkegraf, importaliaser og navnerom per modul er ikke implementert, og kompilatoren er ennå ikke bygget som en pakke.

### 5.4 Deterministisk og effektiv symbolhåndtering
Ordbøker er lister av par med lineært oppslag, og `sortert()` er innsettingssortering (STUBS). En typesjekker med titusener av symboler blir kvadratisk. Kodegenerering må være deterministisk: ingen iterasjon over en hashrekkefølge.

**Status (V10.1):** `Env` i `varde-types` bruker `BTreeMap` for `globals`, `members` og `known`, med tester for 2 000 symboler, skyggelegging og duplikater. Dette fjerner hashrekkefølgen fra den Rust-baserte typesjekken, men Varde-ordbøker er fortsatt lineære. Den Varde-skrevne typesjekken i V10.4 må velge en deterministisk tabell; ytelse er ikke målt.

### 5.5 Rekursjon, stakk og minne
Parser og typesjekk er rekursive. `varde-wasm` har en rammegrense, og mock-verten har historisk hatt problemer med dyp rekursjon. Kompilatoren må enten holde seg under grensen eller bruke eksplisitte stakker.

**Løsning (V10.2–V10.5):** måling av maksimal dybde, eksplisitte stakker der det er nødvendig, og tester på det dypeste lovlige inndataet. Etter hver kompilering kreves 0 levende objekter.

### 5.6 Ytelse
Å kjøre kompilatoren på tolken er tregere enn native Rust. V10 har ikke en egen hastighetsgate, men bootstrap må fullføres innenfor testtidsgrensene. Optimering er ikke lov til å gå foran korrekthet.

**Løsning (V10.5/V10.7):** mål kompileringstid og minne for korpuset og for egen kilde; bruk AOT (`varde-aot`) i bootstrap-harnesset der det er mulig, uten å endre 2x-gaten for AOT.

## 6. Foreslått arkitektur for Varde-kompilatoren

- **Egen pipeline i Varde**, ikke en innpakning av Rust: lexer → AST → typesjekk → egen IR → WASM-bytes. Rust-kompilatoren brukes bare som stage0 og referanse.
- **Samme semantikk og ABI**, ikke samme implementasjon: modulen skal importere `tindr`-funksjoner og eksportere de samme navnene, slik at Tindr og mock-verten kan kjøre den.
- **Direkte WASM-backend først**, uten avansert optimalisering. Korrekthet og determinisme går foran modulstørrelse; optimalisering kan komme etter bootstrap.
- **Egen runtime i modulen** (referansetelling, strenger, lister, ordbøker), skrevet i Varde eller generert av Varde-kompilatoren. Den kan ikke kopiere Rust-koden; semantikken er spesifisert i `docs/spec.md` §6.
- **Ingen skjult Rust-kobling:** stage1/2/3 får bare vertsfunksjoner fra kontrakten. En test leser modulens importer og avviser alt utenfor `tindr` (og eventuelt WASI for stage0-verten).

## 7. Bootstrap-protokoll

Forutsetning: stage0 er den eksisterende Rust-kompilatoren. Den er eneste Rust-avhengighet i bootstrap og skal ikke brukes etter stage1.

1. **Stage0:** `varde build selfhost/kompilator.varde -o stage1.wasm` (eller pakkebygg). Stage0 er Rust.
2. **Stage1:** stage1.wasm kjøres på `varde-wasm` av et lite Rust-harness. Den kompilerer `selfhost/kompilator.varde` til `stage2.wasm` og representativt korpus til sammenlignbare moduler.
3. **Stage2:** stage2.wasm kompilerer samme kilde til `stage3.wasm`.
4. **Fixed point:** `stage2.wasm` og `stage3.wasm` skal være byte-identiske. `stage1` og `stage2` trenger ikke være identiske, fordi stage0 og stage1 kan ha ulik kodegenerering; stage2 og stage3 er samme kompilator og skal være deterministiske.
5. **Uavhengighet:** stage2 og stage3 kjøres uten at Rust-kompilatoren er tilgjengelig; bare `varde-wasm` og harnesset brukes.
6. **Repeterbarhet:** `just bootstrap` fra ren checkout bygger stage0, kjører alle stegene og skriver hasher. Ingen prebuilt binærfiler, ingen nettverk.

Hvis stage2 ≠ stage3: forskjellen er en determinisme- eller kodegenereringsfeil og skal feile bygget, ikke normaliseres bort.

## 8. Milepæler og avhengigheter

| Milepæl | Innhold | Avhenger av | Akseptanse |
|---|---|---|---|
| **V10.0** | denne analysen og planen | — | dokumentene finnes, ingen kodeendring |
| **V10.1** | byte-I/O, `kompilator`-enhet, flerfilspakker, symboltabell, bootstrap-harness-skjelett | V10.0 | bytes round-trip; en Varde `kompilator` med `varde_compile`-ABI bygger «hello»; flerfilspakke bygges; harness kjører stage0 |
| **V10.2** | lexer + tokens + posisjoner i Varde | V10.1 | alle 22 eksempler lexes likt med Rust-lexeren; fuzz uten krasj; norsk/engelsk modus |
| **V10.3** | parser + AST + feilgjenoppretting | V10.2 | alle eksempler parses; negative tester med kode/linje/kolonne; differensial mot Rust |
| **V10.4** | navn, typer, generics, Optional/Result, enum/match, capabilities, blokkering, async/try | V10.3 | 241+ typesjekktilfeller, både gyldige og ugyldige; «fil uten håndtak» feiler; differensial |
| **V10.5** | IR + WASM-backend for kjerne (tall, tekst, kontroll, funksjoner, structs, enums, lister, closures) | V10.4 | alle `tests/run` kjører med riktig utdata og 0 levende objekter |
| **V10.6** | app/`vis`, tjenester, async/await, protokoller, comptime, fullt eksempelkorpus | V10.5 | alle 22 eksempler; V9-UI-/tjeneste-/hot reload-tester fortsatt grønne |
| **V10.7** | kompilatoren kompilerer seg selv; stage1/2/3 | V10.6 | stage2 == stage3 byte-identisk; stage2/3 uten Rust; egne feilmeldinger |
| **V10.8** | herding, ren checkout, CI, AOT/benchmark, dokumentasjon | V10.7 | `just bootstrap`, `just ci`, begge arkitekturer, ingen V9-regresjon |

Hver milepæl får egen `docs/milestones/v10.N.md`, rapport og karakterer. V10.1–V10.8 er ikke «ferdig» før testene over er grønne; en delvis kompilator er ikke self-hosting.

## 9. Verifikasjonsmatrise

| Krav | Test/bevis | Milepæl |
|---|---|---|
| Varde-kompilatoren kompilerer representative programmer | hele `tests/run`, `examples/`, negative `tests/check` | V10.5–V10.6 |
| Den kompilerer sin egen komplette kilde | stage1 bygger `selfhost/` | V10.7 |
| Resultatet er uavhengig av Rust-kompilatoren | stage2/3 kjøres uten stage0; importinspeksjon | V10.7 |
| Gjentatte runder er deterministiske | stage2 == stage3; to kjøringer samme hash | V10.7 |
| Feilmeldinger og posisjoner | negative tester med kode, linje, kolonne, norsk/engelsk | V10.3–V10.4 |
| Minne og opprydding | 0 levende objekter etter hver kompilering; lekkasjetester | V10.5–V10.7 |
| V9-eksempler virker | eksisterende kjøre-/UI-/tjenestetester | V10.6 |
| x86-64/ARM64 svekkes ikke | `varde-aot` spec-korpus + benchmark uendret | V10.8 |
| Negative tester | ugyldig syntaks, typefeil, ugyldig inndata, for stor kilde, ikke-UTF-8 | V10.2–V10.7 |
| Ren checkout | `just bootstrap` fra ny klone | V10.8 |

## 10. Risiko og ikke-mål

**Største risiko:** omfanget. En full port av frontend, typesjekk og alle UI-/tjeneste-/async-delene er 15 000–25 000 linjer Varde, og det er ikke realistisk i én runde. Derfor er oppdelingen ikke kosmetisk: hver milepæl har egne tester og kan stoppes uten å påstå self-hosting.

**Andre risikoer:** ytelse på tolken; determinisme i symboltabeller; rekursjonsgrenser; byte-API som må inn i både Rust- og Varde-kompilatoren; semantisk avvik i UI/async; stage2/3 som ikke blir byte-identiske på grunn av skjult tilstand.

**Ikke-mål i V10:** nye språkfunksjoner utover det kompilatoren trenger; optimalisering for modulstørrelse; full pakkegraf; nye tredjepartsavhengigheter; å erstatte `varde-wasm`, `varde-aot`, mock-verten eller CLI-en med Varde.

## 11. Status

- V10.0 (denne analysen) er levert.
- Ingen kompilatorlogikk er flyttet til Varde ennå. (Historie fra V10.0/V10.1: hele kompilatoren finnes nå i Varde, se `docs/reports/v10.md`.)
- V9-taggen og V9-artefaktene er urørt.
- V10.1-infrastrukturen er levert: byte-I/O, `kompilator`-ABI, flerfilspakke-fundament, deterministisk `Env` og bootstrap-harness-skjelett, med tester. Akseptansen om at en Varde-kompilator bygger «hello» er ikke oppfylt, fordi kompilatorlogikken først kommer i V10.2–V10.5, og ABI-en mangler en feilstatus. V10.1 var derfor ikke formelt ferdig, og V10.2 var ikke startet. (Historie: hello-porten er oppfylt i V10.6, D136, og V10.1 er ferdig.)
- Den reviderte planen står i D76 og i milepælsfilen: V10.1b er en egen hello-gate etter V10.2–V10.5, ikke en senking av kravet. Gaten skal kjøre den ekte Varde-enheten gjennom V9-ABI-en, laste den produserte modulen med `varde-host-mock`, kreve forventet utdata og teste ugyldig kilde, ugyldig ABI-inndata og kompilatorfeil.
