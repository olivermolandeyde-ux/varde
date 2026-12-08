STATUS: CONTINUE

**Ny her?** Les i denne rekkefølgen: `AGENTS.md` (reglene), denne fila (hvor vi er), `docs/ROADMAP.md` (hvor vi skal) og så milepælsplanen som står under «Oppgave». Historikken står i `docs/journal.md`, kjente hull i `docs/STUBS.md`.

- **Milepæl:** V10, der Varde-kompilatoren skrives i Varde (self-hosting). V0–V9 er ferdige og tagget, og Varde 1.0 er `v9`. I V10 er V10.0, V10.1a, V10.2 (lexer), V10.3 (parser og AST) og V10.4 (typesjekk) ferdige. V10.1b, «hello»-porten, venter på V10.4–V10.5. Gren `v10`. V11–V15 og IDE-en er ikke startet og skal ikke startes før V10 er ferdig (`docs/ROADMAP.md`).
- **Oppgave:** V10.5, IR og backend i Varde. Planen er `docs/milestones/v10.5.md` (revisjon 1, ti delsteg 5.0–5.9); ingen kode ennå. V10.4 (typesjekken i Varde, `docs/milestones/v10.4.md`, D108–D121) er ferdig med rapport og karakterer i `docs/reports/v10.4.md`.
- **Sist gjort:**
  - **V10.3 er ferdig** (rapport med karakterer: `docs/reports/v10.3.md`).
  - **V10.4.0:** inventar av Rust-sjekken (160 funksjoner, 132 meldinger) og 14 nye stage0-prober (`tests/stage0_v10_4/`, `stage0_v10_4.rs`).
  - **Probene fant to feil i stage0, og begge er rettet** (D114, D115).
  - **V10.4.1:** kontrakten for sammenligningen er på plass.
    - Rust-sjekken skriver nå en fast tekst («dump») med feil, deklarasjoner, navn, uttrykkstyper og oppløsninger (`tests/support/type_dump.rs`, D116). Varde-sjekken skal skrive nøyaktig den samme teksten.
    - En sammenligner sier hva slags avvik det er (12 klasser), og den er testet med over 6 000 bevisst ødelagte dumper (`type_compare.rs`).
    - Hele feilkatalogen fra Rust (197 meldinger, også E1000–E1131) finnes nå i Varde, og Varde skriver alle 785 sjekkfeil i korpuset likt med Rust (`types_varde.rs`).
  - **V10.4.2:** typene og de sorterte tabellene finnes nå i Varde (`compiler/types.varde`, `compiler/table.varde`). 2 000 tilfeldige operasjoner gir de samme typene, med samme nummer og samme tekst, som i Rust, og tabellene sorterer akkurat som Rust.
  - **V10.4.3:** Varde-sjekken registrerer nå alle navn og deklarasjoner og finner ut hva typenavnene betyr (`compiler/env.varde`). For alle 526 kildene i testen gir det nøyaktig samme resultat og samme feilmeldinger som Rust etter de samme stegene.
  - **V10.4.4:** Varde-sjekken kan nå sjekke funksjonskropper og regne ut typer den ikke får oppgitt (`compiler/body.varde`, første del av `compiler/expr.varde`, `compiler/check.varde`). På 400 genererte programmer og 12 håndskrevne gir den nøyaktig samme feil og typer som Rust.
  - **V10.4.5:** hele typesjekken finnes nå i Varde. Kall, medlemmer, `match`, `do`/`catch`, closures og resten er portet (`compiler/expr.varde`, `compiler/expr_call.varde`), sjekken av at en `match` dekker alle verdier (`compiler/exhaust.varde`) og hele «sjekk programmet»-delen (`compiler/check.varde`). Den interne feilen E9999 er borte (D118).
    - Alle 114 gyldige testfiler (`tests/check/ok`) gir nøyaktig samme resultat i Varde som i Rust, én av dem også med hele standardbiblioteket, pluss 4 håndskrevne kilder (`varde_checker_matches_rust_on_check_ok`).
    - 19 bevisst plantede feil i den nye koden blir alle fanget.
  - **V10.4.6:** feilsiden er bevist. Alle feilfilene (`tests/check/err`) gir nøyaktig samme feilliste i Varde som i Rust (`varde_checker_matches_rust_on_check_err`).
    - 82 nye feilfiler (`e_<kategori>_<navn>.varde`) dekker navn, typer, kall, valgfrie verdier, `match`, håndtak, async, UI, tjenester og «bare én feil» (D119). Rust-sjekken bekreftet hver fils feil før den ble skrevet.
    - Kode som når filer, nett, kamera eller mikrofon uten håndtak, og blokkerende kall i UI-kode, avvises av Varde-sjekken med samme kode, linje og kolonne som filen lover.
    - 28 bevisst plantede feil i feilveiene blir alle fanget. 7 av dem ble først ikke fanget; de førte til 7 av de nye filene.
  - **V10.4.7:** Varde-sjekken er sammenlignet med Rust på hele korpuset, og den sjekker sin egen kompilator.
    - Resten av korpuset (205 kilder: eksempler, `tests/run`, `tests/parse/ok`, spesifikasjonen, app-malen og 12 genererte kilder med mange navn, skygging, 50-feilsgrensen, dype uttrykk og æøå) gir nøyaktig samme resultat som Rust.
    - Alle 22 filene i `compiler/` (14 392 linjer) sjekkes av Varde-sjekken med 0 feil og samme typer som Rust. Først gikk den tom for drivstoff, fordi tabellen over uttrykkstyper ble treg når nøklene kom i uorden. Tabellen har nå en liten sorteringsbuffer (D120), og hele sjekken tar ca. 65–105 s (`just types-slow`).
    - Sjekken gir samme svar når den kjører samme filer to ganger, også baklengs (156 kilder).
    - 130 av 132 meldinger utløses av minst én fil; de to siste kan ikke nås, og grunnen står i testen. 5 nye feilfiler trengtes for det (87 i alt).
    - De store testene kjøres av en ny `just types-slow` (med i `just ci`); utvalg av dem går i `just check`.
    - 5 bevisst plantede feil (4 i den nye tabellen, 1 i 50-feilsgrensen) og én skjult feilfil blir alle fanget. Feilen i grensen ble først ikke fanget; en ny generert kilde med nøyaktig 51 feil fanger den nå.
  - **V10.4.8:** Varde-sjekken tåler tilfeldige endringer og ekstreme programmer.
    - Rundt 2 600 tilfeldig endrede programmer (nye navn, verdier av feil type, fjernede argumenter) gir nøyaktig samme resultat i Varde som i Rust. De fleste av dem har typefeil.
    - De dypeste og lengste uttrykkene parseren godtar, og programmer med 10 000 funksjoner, 10 000 feil, 10 000 lokale navn og 10 000 caser, sjekkes uten krasj og likt med Rust. De store er trege (opptil ca. 3 minutter); det er notert til fartsarbeidet etter V10 (D102).
    - Sjekken bruker høyst 4 002 av de 5 000 kallrammene den har lov til (stakkbudsjettet).
    - Ingen avvik ble funnet. 9 av 10 bevisst plantede feil fanges av fuzzen alene; den siste fanges av en feilfil fra 4.6.
  - **V10.4.9 (gate og rapport): V10.4 er ferdig.** Rapporten er `docs/reports/v10.4.md`.
    - To ferske sensorer satte karakterer etter å ha kjørt testene selv. Ingen karakter var under 4, men begge fant hull, og alle er tettet:
      - Første sensor: dekningssjekken for `match` var ikke testet dypt, og `<` på en Optional hadde ingen feilfil. Nye kilder og feilfiler fanger det nå.
      - Andre sensor: tre plantede feil slapp gjennom (grensene for tall i `UInt16`, en struct som inneholder seg selv gjennom en tuppel, og en melding som sender en ordbok med klasseverdier). Sju nye feilfiler, en ny generert kilde med alle tallgrenser, og fuzzen bytter nå også typenavn og bruker grenseverdier. Alle tre fanges nå av de raske testene.
    - Fuzzen fant en ekte feil i porten: `resolve` slo opp en variabel fra en annen funksjonskropp. Den er rettet slik Rust gjør det, og en feilfil holder på det.
    - 304 feilfiler og 119 gyldige filer gir samme resultat som Rust, og kompilatoren sjekker sine egne 22 filer uten feil.
  - Hele Varde er speilet til GitLab (`gitlab.com/konfidensiell/varde`).
- **Neste steg:**
  - **Neste konkrete oppgave:** V10.5.0, grunnlinje, inventar og prober (planens §7).
    - Lag inventaret: hver Rust-funksjon i `varde-ir` (`ir.rs`, `builder.rs`, `lower.rs`, `rt.rs`, `opt.rs`, `lower_compiler.rs`) og `varde-wasmgen`, med navn og fil, i planens §2.
    - Skriv stage0-prober (`tests/stage0_v10_5/`, `stage0_v10_5.rs`) for 64-bits aritmetikk med omslag og uten fortegn, skift, store `[UInt8]`, lange `match` og rekursjonsdybde.
    - Avgjør de tre åpne valgene i planens §3 (formen på IR-en, flyttall som byte, inndata til koderen) med D122 og videre.
    - Finn stedene der Rust-laveringen bruker `HashMap` og rekkefølgen påvirker utdata (planens §11).
  - Farten tas etter V10 (D102); trege steder føres bare opp underveis.
- **Blokkert:** V10.1b, der en Varde-kompilator skal bygge «hello», krever V10.4–V10.5. En Rust-callback som kompilerer på vegne av enheten er forbudt (D75), og det samme er en hardkodet hello-modul. Andre kjente hull står i `docs/STUBS.md` og er ikke blokkerende for V10.4.

## Husk
- Repoet ligger i `~/Documents/Prosjekter/varde` (tidligere `~/Developer/varde` og `~/Desktop/varde`, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke. x86-64-koden bevises med vår egen emulator (`crates/varde-aot/tests/emu.rs`, D41) og LLVM-dekoding (`just x86-static`). De 8 nativtestene (`tests/native_x86.rs`) er kjørt på ekte x86-64 Linux i GitHub Actions (`.github/workflows/x86-native.yml`, se `docs/reports/x86-native.md`). ARM64 kjøres direkte.
- `origin` finnes (GitHub). `gitlab` er et privat speil på GitLab, `gitlab.com/konfidensiell/varde`, i gruppen Konfidensiell. Oliver ba om det 7. desember 2026, og Mac-ens SSH-nøkkel («MacBook Air (varde)») er lagt inn på kontoen hans. **Push aldri til noen av dem uten at Oliver uttrykkelig ber om det.** Ikke opprett nye eksterne repoer.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 19 minutter, `just parser-slow` ca. 16 minutter og `just check` ca. 1 min 45 s (på strøm, V10.3.9; mer etter V10.4). `just types-slow` tar ca. 6 min, `just check` ca. 3,5 min og `just ci` ca. 28 min (V10.4.9); kjør dem i bakgrunnen med logg i en midlertidig mappe (ikke i repoet). Kjør ikke `just check` samtidig med `just parser-slow`: da når `cargo test` 300-sekundersgrensen i `just check` (signal 14). Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`; en seksjon kan bare forekomme én gang (custom unntatt); memarg-justeringen har flaggbit over bit 5, og tekstformatet kaller dem «malformed».
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.
- `.wast`-korpuset har tekstmoduler med `(type $t)` som kan komme etter funksjonen; assembleren løser typebruk i en egen runde før kroppene kodes, og en type som fører med seg parametre gjør dem til lokale 0..n.
- Spec-korpuset er 38 filer i `tests/spec/` (Apache-2.0, data). Hoppene (1 676 saker) er ført i `docs/STUBS.md`; ikke fjern dem uten å utvide motoren.
- Varde-genererte moduler har *flere* funksjoner med én parameter (runtime-hjelpere), så tester som leter etter «funksjonen» må velge på mer enn parameterantallet. Kall kan ha flere resultater (tupler), og `varde-aot` skriver derfor flere målregistre per instruks.
- I x86-64-koderen: hoppet etter `br`, `br_if` og hver `br_table`-arm må komme etter parameterkopiene, ellers faller kontrollen gjennom til neste blokk i rekkefølgen. `cmp` skal ikke skrive tilbake – den setter bare flagg.
- Registerfordelingen: teller man alle bruk som «oppover eksponerte», blir alt levende tilbake til inngangsblokken og alt spilles. `rax`, `rcx`, `rdx`, `r11` er skrap, `r15` er instans, `rbp` er ramme – ni allokerbare heltallsregistre.
- Emulatoren i `tests/emu.rs` skiller minne fra ramme på basisregisteret: `[rbp]`/`[rsp]` er rammen, `[r15]` er instansen, alt annet er lineært minne. Den setter selv ord 1 i instansen til minnets størrelse; glemmer du det, felter hver grensesjekk. Den bruker base 0 som standard – grensesjekken må derfor også testes med en base som ikke er null, ellers skjules feil av typen «absolutt adresse sammenlignet med størrelsen».
- Hele Varde-korpuset kan nå kodes. Det som gjenstår er grenser for vertskall (flyttall, flere resultater, mer enn seks argumenter) og ytelse, ikke manglende opkoder (se `docs/STUBS.md`).
- `call_indirect` er på plass (D47), tabellen fylles av `runtime::layout` (D48), begge flyttallbreddene kodes på begge arkitekturer (D49, D50, D54), importerte funksjoner kalles gjennom vertskalltabellen (D51), og alle konverteringene er komplette (D53, D55).
- AOT-driveren for korpuset er `crates/varde-aot/tests/spec.rs`: 6 870 `assert_return`, 157 `assert_trap`, 3 122 hoppet over, 0 feil på begge arkitekturer. Den kjøres av `cargo test --workspace` (ca. 23 s for x86-64-emulatoren). Hoppene er asserts uten en modul backenden bygde, `table`-felt, `module quote` og post-MVP-instruksjoner.
- Fuzzdriveren `crates/varde-aot/tests/fuzz.rs` sammenligner AOT mot tolken. Generatoren der er det tette fôret (alle programmer gyldige); bytemutantene er det brede (ca. 7 % gyldige). Sammenligningen godtar ulik NaN-payload, og hopper over moduler med import, `start` eller `memory.grow` (se `docs/STUBS.md`).
- Ytelse: målekommandoen er `cargo test --release -q -p varde-aot --test bench -- --ignored --nocapture`; gaten ligger i `crates/varde-aot/tests/bench.rs` og skal ikke endres. Mål én endring om gangen og disassembler med `otool -tV` før du tror på et tall. Release-krasj i JIT-testen som også finnes på `0b76d5c` er pre-eksisterende; reproduser med `--release` før du peker på siste commit. Testdriverens kallkontekst (resultatpar, mål, instans, argumentmatrise) må eies i én `Box` som sendes som ekte peker – ellers behandler optimaliseringen den som død, og det krasjer bare i release.
- Tanken bak AOT-koden på ARM64: argumenter i `x0`–`x5` og `d0`–`d5`, resten på stakken i 16-byte spor, resultater i de samme registrene, alle allokerbare registre callee-saved, rammen lagret med `stp`/`ldp` (D61). Konstanter brettes inn i operanden der ISA-en har et immediate (D60), og konstanttabellen nøkles på antall definisjoner, ikke på register.
- LSP-en teller kolonner i UTF-16-kodeenheter, ikke byte eller tegn: `æøå` er én, emoji to (D62). Testen `lsp::diagnostics_follow_the_text_and_count_utf16` låser det. Dokumenter synkroniseres fullt (`change: 1`).
- Pakkeformatet er `VARDEPKG` + formatbyte 1 + u32 liten-ende manifestlengde + JSON + WASM (D63). Håndtall i manifestet: logg 1, appens vindu 2, så `uses` i kilderekkefølge; tjenester starter på 2. `varde.lock` har FNV-1a-64-fingeravtrykk, ikke kryptografi, og ingen avhengighetsgraf ennå.
- Hot reload krever at data-segmentene slutter på samme offset, likt antall globale verdier, lik minnestørrelse og lik funksjons- og tabellform; ellers avviser `App::reload` byttet (D64). Ventende vertsoperasjoner blokkerer også. Apper eksporterer `render`, som tegner på nytt uten å initialisere; `start` gjør begge deler. Modulbyttene eies av `Instance::from_owned`; ikke gjeninnfør `Box::leak`.

<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
