STATUS: CONTINUE

- **Milepæl:** V7 AOT (V0–V6 er ferdige og tagget; `v6` er merget til `main`). Oppgave 1 er ferdig
- **Oppgave:** 2 i `docs/milestones/v7.md`: registerfordeling med spilling og rammelayout, testet på funksjoner med mange samtidige verdier
- **Sist gjort:** `varde-aot` er opprettet (`no_std` + `alloc`, ingen tredjepart, bygger for `x86_64-unknown-none` og `aarch64-unknown-none` gjennom `just nostd`). `lower()` gjør en validert modul om til en kontrollflytgraf av grunnblokker med virtuelle registre (D41): operandstakken finnes ikke lenger, hver kant bærer verdiene målblokken tar som parametre, og uoppnåelige blokker kastes. Alle felt er dekket: konstanter, lokale, globale, minne, `memory.size`/`grow`/`copy`/`fill`, `select`, kall (også med flere resultater), `call_indirect`, `br`/`br_if`/`br_table`, `return`, `unreachable` og alle numeriske opkoder. Bevis: `aot::every_run_test_lowers_to_blocks` (alle programmer i `tests/run`), `aot::control_flow_becomes_a_cfg` (løkke bakoverkant og `BrIf`) og `aot::entry_block_takes_the_parameters`; `just check`, clippy og `just nostd` grønne. Beslutningen om hvordan x86-64 bevises uten qemu står i `docs/decisions.md` D41
- **Neste steg:** Registerfordeling (oppgave 2): lineær skanning over hver funksjon, spill til en egen ramme når trykket blir for stort, og et rammelayout som backendene kan bruke. Testen skal ha funksjoner med flere samtidige verdier enn det finnes registre, og kontrollere at hver virtuell register får en plass eller en spillplass, at kantene kopierer riktig, og at rammen er justert. Deretter x86-64-backenden (oppgave 3)
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke; D41 sier at x86-64-koden bevises med vår egen emulator i testkoden, og ARM64 kjøres direkte.
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som har kostet runder: versjonsfeltet er fire rå byte (ikke LEB128); hver del-leser må bære en absolutt base-offset; `memory.size`/`grow` tar én reservert null-byte, `memory.copy` tar to og `memory.fill` én – glemmes de, leses nullene som `unreachable`; en seksjon kan bare forekomme én gang (custom unntatt); memarg-justeringen har flaggbiter over bit 5, og tekstformatet kaller dem «malformed».
- I validering må `pop` ta imot forventet type når rammen er utilgjengelig – ikke godta `i32` som standardtype.
- Fuzzeren skal ikke sammenligne to kjøringer av samme mutant: en mutant kan endre minnet mellom kjøringene.
- En `World` som tas ut av `State` mens en app kjører, gjør at vertsfunksjoner ser en tom verden; la den ligge og kall `advance_own` i stedet.
- `.wast`-korpuset har tekstmoduler med `(type $t)` som kan komme etter funksjonen; assembleren løser typebruk i en egen runde før kroppene kodes, og en type som fører med seg parametre gjør dem til lokale 0..n.
- Spec-korpuset er 38 filer i `tests/spec/` (Apache-2.0, data). Hoppene (1 676 saker) er ført i `docs/STUBS.md`; ikke fjern dem uten å utvide motoren.
- Varde-genererte moduler har *flere* funksjoner med én parameter (runtime-hjelpere), så tester som leter etter «funksjonen» må velge på mer enn parameterantallet. Kall kan ha flere resultater (tupler), og `varde-aot` må derfor skrive flere målregistre per instruksjon.

<!-- SPDX-License-Identifier: Apache-2.0 -->
