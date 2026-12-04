STATUS: CONTINUE

**Ny her?** Les i denne rekkefølgen: `AGENTS.md` (reglene), denne fila (hvor vi er), `docs/ROADMAP.md` (hvor vi skal) og så milepælsplanen som står under «Oppgave». Historikken står i `docs/journal.md`, kjente hull i `docs/STUBS.md`.

- **Milepæl:** V10, der Varde-kompilatoren skrives i Varde (self-hosting). V0–V9 er ferdige og tagget, og Varde 1.0 er `v9`. I V10 er V10.0, V10.1a og V10.2 (lexer) ferdige. V10.3 (parser og AST) pågår. V10.1b, «hello»-porten, venter på V10.2–V10.5. Gren `v10`. V11–V15 og IDE-en er ikke startet og skal ikke startes før V10 er ferdig (`docs/ROADMAP.md`).
- **Oppgave:** V10.3, parseren i Varde. Planen er `docs/milestones/v10.3.md` (revisjon 2, godkjent av Oliver), med beslutningene D86–D97 i `docs/decisions.md`. Trinn 3.0–3.2 er ferdige, og trinn 3.3 er neste. Selve parseren er ikke skrevet ennå.
- **Sist gjort:**
  - V10.3.2, tallverdier og E0006. `compiler/numbers.varde` gjør skrivemåten om til en verdi med bare heltall, ikke `Float` (D88):
    - heltall blir `UInt64`;
    - flyttall blir IEEE 754-bitmønster, regnet eksakt med `BigNat` i base 2²⁴ og Knuths algoritme D, med avrunding til nærmeste og partall ved likhet;
    - for store flyttall gir overflyt.
  - `lex_values` gir E0006 inne i lexerløkka, slik Rust gjør (D96).
  - V10.2-lexerens egen E0126 er fjernet, så lexeren er lik Rusts `lex_all` (D97).
  - **Bevist (`numbers_v10_3`, `numbers_varde`):**
    - O1 = O2 = O3, og Varde er lik alle tre: 2 592 konstruerte vektorer, 5 172 Rust-literaler og 22 faste verdier;
    - 100 000 tilfeldige literaler i `just parser-slow`;
    - 1 216 heltall og 403 divisjoner;
    - alle klasser i §7.2 er dekket;
    - lexeren med verdier er lik `lex_all` på hele korpuset, tallfilene og feilgrensetilfellene.
  - **Kjøringer:**
    - Ny `just parser-slow` er lagt til i `just ci`.
    - `just check` er grønn på 4:10; testbinærene bruker 218 s, nær grensen på 240 s i planens §13.
    - V10.3.1 (`1755230`) og veikartet (`a8190cc`) ligger i journalen.
- **Neste steg:**
  - **Først, før V10.3.3:**
    1. Kjør `just ci` på nytt med strøm tilkoblet. Den ble ikke fullført for `6c59005`, fordi maskinen var strupet på 4 % batteri, og `cargo test --workspace` gikk over 300 s.
    2. Gjør `just check` robust etter planens §13. `numbers_varde` bruker 75 s, mest på lexer-med-verdier over hele korpuset. Flytt den fulle korpusdelen til `#[ignore]` i `just parser-slow`, og behold en fast delmengde i `just check`: tallfilene, feilgrensetilfellene, `tests/parse/err` og de syntetiske kildene. Før målingene i en D-beslutning.
  - **Deretter:** V10.3.3, parserkjerne, katalog og `lex_range` (planens §12).
  - Første konkrete oppgave er `lex_range(source, start, end, norwegian)` i `compiler/lexer.varde` med starttilstanden fra D90. Den bruker `float_values` (D96) og bevises med `lex_range_matches_rust`.
  - Så kommer:
    - E0100–E0128 i `compiler/diagnostics.varde` (`diagnostic_catalogue_matches_rust_catalogue`);
    - `edit_distance` (`edit_distance_matches_rust`);
    - `compiler/parser_core.varde` med `record`, `merge_errors` (M1–M4), tilbakerulling og commit-punkt.
  - Tidsbudsjettet i `just check` er nesten brukt opp. Neste store Varde-test må deles slik §13 sier: en fast delmengde i `just check`, og resten i `just parser-slow`.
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
