STATUS: CONTINUE

- **Milepæl:** V6 Egen WASM-motor (V0–V5 er ferdige og tagget)
- **Oppgave:** 5 i `docs/milestones/v6.md`: tolken. Oppgave 3 (det offisielle `.wast`-korpuset) tas rett etterpå, siden den trenger både validator og tolk
- **Sist gjort:** Validatoren er ferdig (`crates/varde-wasm/src/validate.rs`, D38): hele modulen sjekkes – typeindekser, eksporter, startfunksjon, globale initialverdier, element- og datasegmenter – og hver funksjonskropp med operandstakk og kontrollrammer, inkludert `unreachable`-polymorfi, `br_table`, `call_indirect`, lokale/globale og minne. Feil bærer funksjon og instruksjonsindeks. Testene dekker de klassiske feilene (feil resultattype, stack under flyt, ukjent lokale/label/funksjon/type, `if` uten `else`, `br_table` med ulike typer, skriving til uforanderlig global, `memory.size` uten minne) og validerer alle modulene kompilatoren lager: alle kjøretester, hovedeksemplene og app-, tjeneste- og async-enhetene (75+ moduler).
- **Neste steg:** Tolken: `varde-wasm/src/interp.rs` med verdi-stakk, kallrammer (ingen vertsrekursjon), minne med grenser, globale, alle numeriske operasjoner 0x45–0xC4, `memory.copy`/`fill`, feller (deling på null, overflyt, utenfor minnet, `unreachable`, `call_indirect`-typefeil, stackutømmelse) og drivstoff. Test den mot de samme modulene, og mål den mot `wasmi`.
- **Blokkert:** ingenting

## Husk
- Repoet ligger i `~/Developer/varde` (flyttet fra `~/Desktop/varde` 2026-11-15, se D18). Skrivebordet synkes med iCloud og skal ikke brukes.
- Maskinen er en Mac (Apple Silicon). `qemu-user` finnes ikke her; løses i V7 (se `docs/decisions.md` D4).
- Ingen `origin`. Ikke opprett eksternt repo selv; Oliver gjør det om han vil.
- Ikke installer programvare uten at Oliver sier ja. Ikke rør `~/Desktop/tindr-os` (kun lesing).
- Hold rundene små og commit ofte; økten kan bli avbrutt når som helst.
- `just ci` tar ca. 10 minutter; kjør den i bakgrunnen og les `/tmp`-loggen. Testtjenester kan gjøre blokkerende arbeid og får `SERVICE_FUEL` per melding.
- WASM-formatfeller som kostet en runde i V6: versjonsfeltet er fire rå byte (ikke LEB128), og hver del-leser må bære en absolutt base-offset, ellers peker alle feil på byte 0.

<!-- SPDX-License-Identifier: Apache-2.0 -->
