STATUS: CONTINUE

**Ny her?** Les i denne rekkefølgen: `AGENTS.md` (reglene), denne fila (hvor vi er), `docs/ROADMAP.md` (hvor vi skal) og så milepælsplanen som står under «Oppgave». Historikken står i `docs/journal.md`, kjente hull i `docs/STUBS.md`.

- **Milepæl:** V10, der Varde-kompilatoren skrives i Varde (self-hosting). V0–V9 er ferdige og tagget, og Varde 1.0 er `v9`. I V10 er V10.0, V10.1a og V10.2 (lexer) ferdige. V10.3 (parser og AST) pågår. V10.1b, «hello»-porten, venter på V10.2–V10.5. Gren `v10`. V11–V15 og IDE-en er ikke startet og skal ikke startes før V10 er ferdig (`docs/ROADMAP.md`).
- **Oppgave:** V10.3, parseren i Varde. Planen er `docs/milestones/v10.3.md` (revisjon 2, godkjent av Oliver), med beslutningene D86–D94 i `docs/decisions.md`. Trinn 3.0 og 3.1 er ferdige. Neste er trinn 3.2. Selve parseren er ikke skrevet ennå.
- **Sist gjort:**
  - V10.3.2, første del: oraklene. `crates/varde-cli/tests/support/decimal.rs` (O2, IEEE-vektorer fra definisjonen med bare heltall, og O3, faste verdier) og `crates/varde-cli/tests/numbers_v10_3.rs`. O1 = O2 på 2 592 vektorer, O1 = O3 = O2 på 18 faste verdier, og Rust-lexerens feil er sortert etter start (S8). S8 og S9 er avgjort. Ingen Varde-kode ennå.
  - V10.3.1, commit `1755230`. Skjemalåsen er ført i D86 i `c611a61`.
  - **Varde-filene:** `compiler/ast.varde` er AST-skjemaet, en arena med typede id-er. `compiler/ast_dump.varde` er dumperen og bruker en løkke i stedet for rekursjon. `compiler/ast_check.varde` sjekker invariantene I1–I8.
  - **Testkoden** i `crates/varde-cli/tests/support/` har referansedumperen i Rust, generatoren, korpuset (302 kilder) og sammenligneren.
  - **Bevist:**
    - 302 av 302 trær dumpes likt i Rust og Varde;
    - 183 av 183 trekk fra `ast.rs` er dekket og dumpes likt;
    - spenninneslutning gjelder i 16 356 trær (D94);
    - sammenligneren fanger alle 11 avviksklasser;
    - hver invariant avviser sin korrupsjon.
  - **Rettet i stage0 (D93):** tabellmetoder på klassefelt kopierte hele tabellen.
  - **Spec:** §3 har fått `compiler_decl` (D92).
  - **Målt:** typede id-er koster 1,30x (S12).
  - **Kjøringer:** `just check` er grønn på 176,1 s, og `just ci` er grønn på 5:00. Testlisten gikk fra 489 til 510, og ingen test ble fjernet.
  - Detaljer og testutskrift står i `docs/journal.md` under «V10.3.1».
- **Neste steg:** V10.3.2, tall og E0006 (planens §7, §12 og D88). Orakelsiden er ferdig (se under). Neste konkrete oppgave er `compiler/numbers.varde`: heltallsverdien som `UInt64` fra skrivemåten (§7.5) og flyttall som IEEE 754-bitmønster med `BigNat` i base 2²⁴ og bare heltall (§7.3), uten `Float`. Den bevises med en Varde-driver mot O1, O2 og O3 (`numbers_int_values_match_rust`, `numbers_float_bits_match_rust`, `numbers_float_bits_match_construction_vectors`, `numbers_golden_ieee_vectors`, `numbers_cover_every_class` og `numbers_use_no_float`). Deretter kommer tallpasset med E0006 i `parse_source` og `lex_range`-veien.
- **Blokkert:** V10.1b, der en Varde-kompilator skal bygge «hello», krever V10.3–V10.5. En Rust-callback som kompilerer på vegne av enheten er forbudt (D75), og det samme er en hardkodet hello-modul. Andre kjente hull står i `docs/STUBS.md` og er ikke blokkerende for V10.3.

## Husk
- Repoet ligger i `~/Documents/Prosjekter/varde` (tidligere `~/Developer/varde` og `~/Desktop/varde`, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke. x86-64-koden bevises med vår egen emulator (`crates/varde-aot/tests/emu.rs`, D41) og LLVM-dekoding (`just x86-static`). De 8 nativtestene (`tests/native_x86.rs`) er kjørt på ekte x86-64 Linux i GitHub Actions (`.github/workflows/x86-native.yml`, se `docs/reports/x86-native.md`). ARM64 kjøres direkte.
- `origin` finnes (GitHub). **Push aldri uten at Oliver uttrykkelig ber om det.** Ikke opprett nye eksterne repoer.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 5 minutter og `just check` ca. 3 minutter; kjør dem i bakgrunnen med logg i en midlertidig mappe (ikke i repoet). Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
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

<!-- SPDX-License-Identifier: Apache-2.0 -->
