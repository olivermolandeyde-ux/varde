<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Rapport: AOT, sakte sti og x86-64 (D81)

Utgangspunkt `527ca8e`. Undersøkelsen og designet står i `docs/analysis/aot-slow-path-and-x86.md`; beslutningen er D81. Alt er målt på ARM64 på denne maskinen.

## 1. Hovedfunn
Oppgaven var å se på den trege stien (to stakkgrensesjekker, entry-testen to ganger). Målingene viste at den ikke var der kostnaden lå:

| Hva ble målt | Effekt på `recursion` |
|---|---|
| Kompakt ramme (5 færre instruksjoner på trege sti) | ingen (38,65 vs 38,8 µs) |
| Fjerne stakksjekken på blad-stien | ingen (38,5 vs 38,7 µs) |
| Fjerne `mov w0, w0` på blad-stien | **−3,5 µs (−9 %)** |
| A: flytte entry-sjekken ut av den trege stien | −0,13 µs |
| B: entry-testen én gang i stedet for to | −0,23 µs |

`mov w0, w0` er en 32-bits selvflytting av resultatet i basistilfellet. Den nullstiller øvre halvdel og kan derfor ikke elimineres av prosessoren, og den ligger på avhengighetskjeden (høyre barns indeks avhenger av venstre barns resultat). Kostnaden er latens, ikke antall instruksjoner, og det forklarer hvorfor tre færre instruksjoner på den trege stien ikke ga noe. Tid per kall bekrefter at gapet mot Rust lå i bladstien: bladkall 1,20 ns mot 0,85 ns, men tre kall (`tree(1,3)`) 2,46 ns mot 1,93 ns.

## 2. Endringer
- **C (fast path):** et resultat som allerede ligger i `x0` flyttes ikke (`Return` i `aarch64.rs`).
- **A (slow path):** entry-sjekken flyttet fra funksjonens start til starten av den frameless utgangen. Rammens egen sjekk gjør jobben på den trege stien.
- **B (slow path):** den originale entry-blokken går rett til den trege siden når ingenting annet grener til den; den døde blad-siden fjernes (`shrink.rs`, `dce::successors`).
- **Ikke gjort:** kompakt ramme og fjerning av blad-stiens stakksjekk (ingen effekt; sistnevnte ville dessuten endret hva som trapper). x86-64 er undersøkt, ikke implementert.

## 3. Generert kode (`tree`)
Blad-stien, før (`527ca8e`) og etter:

```
før (8 instr. på bladstien)            etter (7)
  lsl  w7, w0, #1                        lsl  w7, w0, #1
  cmp  w7, w1                            cmp  w7, w1
  b.ls slow                              b.ls slow
  ldr  x12, [x28, #16]                   ldr  x12, [x28, #16]
  cmp  sp, x12                           cmp  sp, x12
  b.ls overflow                          b.ls overflow
  mov  w0, w0         <- fjernet         ret
  ret
```
Den trege stien før: entry-sjekk (3), prefiks-test (3), rammeoppsett med egen sjekk (8), parameterflytting, så testen *en gang til* (`lsl; cmp; mov; b.ls`) og en død `mov; b` for blad-siden. Etter: prefiks-test (3), rammeoppsett med egen sjekk (8), parameterflytting, `lsl`, og rett inn i den rekursive stien.

| `recursion` | før | etter |
|---|---|---|
| ord | 61 | 56 |
| callee-saved lagringer/hentinger | 6 | 6 |
| rammeoppsett | 1 | 1 |
| spill | 0 | 0 |

`hash` (29 ord, ingen ramme) og `memory` (80 ord) er uendret.

## 4. Korrekthet
- Hver sti trapper på nøyaktig det den gjorde før. Blad-stien sjekker stakkgrensen før retur; den innrammede stien etter rammeoppsettet, som før D80. Ingen sjekk er fjernet.
- B er trygg fordi `S` bare nås når kopien valgte sakte side, og testen er ren. Hvis noe annet grener til entry-blokken beholdes den ekte testen. (Lowering lager i dag ikke slike grener, så den veien er ikke dekket av en test; den er bare vakt.)
- C: backenden forutsetter aldri null øvre halvdel av et `i32`-register; `i64.extend_i32_u` og adresser nullstiller selv. `nothing_depends_on_the_upper_half_of_an_i32` kjører 10 funksjoner (hvorav to med frameless tidlig utgang som holder parameteren i `x0`) med skitten øvre halvdel i tre varianter og krever samme svar som tolken.
- Nye tester: `nothing_depends_on_the_upper_half_of_an_i32` og `the_slow_path_makes_neither_the_entry_test_nor_the_stack_check_twice` (13 i `tests/shrink.rs`). Mutasjonskontroller: å fjerne nullstillingen i `extend_i32_u` feiler den første (`widen_early`); å slå av B feiler den andre (2 mot 1 sammenligning); å flytte entry-sjekken tilbake feiler den også.

| Kommando | Resultat |
|---|---|
| `just check` | exit 0 |
| `just ci` (test, nostd, fuzz 300 000, bench, slow, selfhost) | exit 0, 4 min 50 s |
| `cargo test --release -p varde-aot` | grønn |

## 5. Målinger (samme metodikk som `e9b655e`)
| Tilstand | n | `recursion` AOT (median ± sd) | forhold (median, min–maks) |
|---|---|---|---|
| `527ca8e` | 20 | 39,11 ± 0,18 µs | 1,47 (1,46–1,74) |
| + A | 20 | 38,98 ± 0,20 µs | 1,47 (1,45–1,48) |
| + A + B | 20 | 38,75 ± 0,24 µs | 1,46 (1,45–1,80) |
| + A + B + C | 20 | 35,11 ± 0,17 µs | 1,32 (1,32–1,34) |
| endelig | 60 | 35,12 ± 0,17 µs | 1,32 (1,32–**1,57**) |

`hash` 1,26x og `memory` 1,30x er uendret (60 kjøringer: 224,9 ± 0,1 µs og 618,1 ± 0,8 µs; Rust 179,2 og 474,7). Maksimum 1,57 er en kjøring der Rusts referanse var i sin raskeste modus (22,4 µs; tidligere sett ned til 19,6). Mot den raskeste Rust-tiden vi har sett er forholdet 35,1/19,6 = 1,79, mot 1,99 før. Terskelen på 2x er uendret.

## 6. x86-64
Undersøkt, ikke implementert (`docs/analysis/aot-slow-path-and-x86.md`). Kort: de fem registrene som kunne bli flyktige (`rsi, rdi, r8, r9, r10`) tas fra de ni allokerbare, så antall callee-saved går fra ni til fire; parametere ligger på stakken (D66), så en frameless inngang må lese `[rsp+8+8i]`; og ytelsen kan ikke måles her (D41). Teststrategien er lagt (emulatoren og spesifikasjonskorpuset for korrekthet, den plattformuavhengige orakeltesten for flyktige registre, instruksjonstall i emulatoren som eneste proxy) og anbefalingen er D66 først.

## 7. Gjenstående begrensninger
- 1,79x mot Rusts raskeste modus er bedre enn 1,99x, men er målt på én kjerne på én maskin.
- Delingen dekker bare rene prefikser (ingen `load`), og bare ARM64.
- B-grenen «noe annet grener til entry-blokken» er ikke testet fordi lowering ikke lager den.
- Verter som leser hele `x0` som `u64` for et `i32`-resultat må maskere (FOR-TINDR, STUBS). Ingen kjent vert gjør det.
