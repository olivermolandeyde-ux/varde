# Full benchmark: Varde AOT (x86-64) mot Rust

Dato: 2026-12-14. Commit: `8bdceeb` (gren `v10`). Skrevet for en uavhengig vurderer som skal avgjøre om vi går videre eller fortsetter med ytelse.

## 1. Kort svar

- Målet var «nær så bra som Rust», konkret innen 1,5× av vanlig Rust (eller 1,25× av Rust med overflow-sjekk) for alle programmer.
- **Oppnådd for 5 av 10 programmer** (bintrees, dispatch, mandelbrot, strings, dict i gode kjøringer; fib mot Rust med sjekk).
- **Ikke oppnådd for 4 programmer:** primes (ca. 2,4×), nbody (ca. 2,8–4×), spectral (ca. 2,4×), collatz (ca. 1,8×, men ca. 1,1× mot Rust med sjekk).
- Karakter fra uavhengig reviewer, runde 2 (HEAD `17c1e3f`): korrekthet 4, ærlighet 4, **ytelse 3**, ingeniørkvalitet 4, helhet 4. Målet er 5 i alle kategorier. D153 (fib-selvinlining) er ikke vurdert ennå.
- Min anbefaling: **fortsett**. Ytelseskarakteren 3 er under målet, og det som gjenstår (løkke-invariant hoisting, aliasanalyse, primes) er kjent, avgrenset arbeid. Men gevinsten per økt er nå mindre (typisk 5–10 %), så vurderer må avgjøre om 5 i ytelse er verdt innsatsen.

## 2. Maskin og metode

- Skyen: 4 kjerner, Intel Xeon @ 2,1 GHz, Linux 6.18, rustc 1.99.1. Maskinen er delt/virtualisert.
- Kjørt på rolig maskin (workspace-tester ferdig først). 5 hele kjøringer av `cargo test --release -p varde-aot --test perf_varde -- --ignored --nocapture`.
- «Rust» = samme algoritme i vanlig Rust (release). «Rust sjekket» = samme med overflow-sjekk (der målt).
- **Tidtakingen er støyete: opptil ±30 %.** nbody er bimodal (ca. 25 ms eller ca. 48 ms med identisk kode). Derfor viser jeg best, median og spenn, og **instruksjonstall (valgrind) som den pålitelige målingen**.
- Varde-koden er typet (`X86_64Typed`: antar at minneaksess er riktig typet). Dette er slik perf-riggen og Varde-kompilatormodulene kjører; **det er ikke koblet inn i CLI-en ennå.**

## 3. Tid per program (5 kjøringer)

| Program | Varde beste | Ratio mot Rust (min / median / maks) | Ratio mot Rust sjekket (min / median / maks) |
|---|---|---|---|
| fib | 12,2 ms | 1,32 / 1,51 / 1,93 | 0,84 / 0,88 / 0,96 |
| collatz | 93,3 ms | 1,82 / 1,86 / 2,21 | 1,06 / 1,12 / 1,41 |
| primes | 20,2 ms | 2,29 / 2,39 / 3,29 | 2,04 / 2,22 / 3,12 |
| mandelbrot | 9,2 ms | 1,29 / 1,40 / 1,46 | – |
| bintrees | 103,7 ms | 0,88 / 0,96 / 1,15 | – |
| nbody | 24,6 ms | 2,84 / 3,15 / 4,12 | – |
| spectral | 21,3 ms | 2,34 / 2,56 / 3,06 | 1,20 / 1,37 / 1,92 |
| dict | 2,05 ms | 1,43 / 1,78 / 2,02 | 0,87 / 1,80 / 3,59 |
| dispatch | 56,5 ms | 1,04 / 1,04 / 1,10 | 1,04 / 1,06 / 1,10 |
| strings | 0,48 ms | 1,35 / 1,42 / 1,53 | – |

Lavere er bedre; 1,00 = like rask som Rust. Tall under 1 betyr at Varde var raskere.

## 4. Instruksjonstall (deterministisk, valgrind callgrind)

`scripts/perf_count.sh` kjørt nå, mot baseline i `docs/reports/perf-instr.txt` (toleranse 3 %): alle 10 «ok».

| Program | Instruksjoner nå | Ved start av ytelsesarbeidet | Endring |
|---|---|---|---|
| fib | 133 521 964 | 176 M | −24 % |
| collatz | 503 102 384 | 623 M | −19 % |
| primes | 313 374 415 | 390 M | −20 % |
| mandelbrot | 97 781 283 | – | – |
| bintrees | 1 407 607 317 | – | – |
| nbody | 422 570 744 | 470 M | −10 % |
| spectral | 379 995 043 | 406 M | −6 % |
| dict | 38 433 373 | – | – |
| dispatch | 537 511 643 | 588 M | −9 % |
| strings | 7 801 963 | – | – |

## 5. WAT-kjerner (`perf_x86`, én kjøring, uten typet antakelse)

| Kjerne | AOT | Rust | Ratio |
|---|---|---|---|
| hash | 281 µs | 34 µs | 8,17 |
| memory | 907 µs | 340 µs | 2,67 |
| recursion | 83 µs | 50 µs | 1,66 |
| hash_xs | 419 µs | 418 µs | 1,00 |
| memory_xs | 1,17 ms | 1,10 ms | 1,07 |

Merk: `hash` (8×) og `memory` (2,7×) er den **utypede** veien (hver aksess får fullt sjekkregime). Den er ikke det samme som tabellen i §3. Dette er en ærlig svakhet: for kode som ikke kan bruke typet minne er vi langt unna.

## 6. Tester og kvalitet (HEAD `8bdceeb`)

- `cargo test --workspace`: 109 testbinærer ok. `cargo test -p varde-aot`: 21 ok. `just x86-native`: 9 ok. clippy og fmt rene.
- Bootstrap stage1 = stage2 = stage3 (977 496 B) sist verifisert ved D151. Ingen Varde-modul er endret siden, så ikke kjørt på nytt for D153.
- Planlagte feil (plantet kodefeil for å se at testene fanger dem) er fanget for alle sentrale mekanismer i D152/D153. Reviewer fant at 8 av 14 plantede feil først ikke ble fanget. Dette er fylt med nye tester; 2 vurdert som ekvivalente mutanter.
- Reviewer fant ett ekte bug (hoisted bounds check når første instruksjon overskriver adresseregisteret). Fikset, med test.

## 7. Det som ikke er verifisert / ærlige begrensninger

1. **ARM64 er aldri kjørt.** Alle endringer i ARM64-backend er kun kompilert, ikke eksekvert (skyen er x86-64). Oliver må kjøre `cargo test -p varde-aot` og `just bench` på ARM64.
2. **Typet lowering er ikke levert i CLI.** Tallene gjelder perf-rigg og kompilatormoduler, ikke `varde build` for brukerprogrammer.
3. Tidtaking ±30 % (se §2). Én enkelt kjøring kan ikke brukes til å avgjøre noe; bruk instruksjonstallene.
4. D153 (selvinlining) er ikke grader av en ny uavhengig reviewer.
5. Målet 1,5× er ikke nådd for primes, nbody, spectral (og collatz mot Rust uten sjekk).

## 8. Hva som gjenstår for å nå mål (reviewerens krav til karakter 5)

- primes: eierskaps- og grensesjekk per tilordning (ca. 33 instruksjoner per iterasjon i sil-løkka), eventuelt kompakt `[UInt8]`.
- nbody/spectral: flytte invariante laster ut av løkker (LICM) + typebasert aliasanalyse; pinnet minnebase-register med SIB-adressering (ca. 10–15 %).
- ARM64 på ekte maskinvare; AOT koblet inn i CLI med typet lowering.
- Instruksjonsport (`just perf-count`): levert.

## 9. Spørsmål til vurderer

1. Er 1,5× av Rust fortsatt riktig mål, eller er «innen 2× og 5 av 10 under 1,5×» godt nok for V11?
2. Er det riktig å prioritere ARM64-verifikasjon og CLI-kobling (ikke ytelse) før mer optimalisering, siden ingenting av ytelsen når brukerne ennå?
3. Skal vi akseptere ytelseskarakter 4 og gå videre?

## 10. Reproduksjon

```bash
PERF_ONLY=nbody cargo test -q --release -p varde-aot --test perf_varde -- --ignored --nocapture
cargo test -q --release -p varde-aot --test perf_x86 -- --ignored --nocapture
scripts/perf_count.sh
```
