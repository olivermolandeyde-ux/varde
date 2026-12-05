<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# AOT: sakte sti, målt kostnad per operasjon, og x86-64 (D81)

Utgangspunkt: commit `527ca8e` (D80). Dette er undersøkelsen og designet som ble skrevet før koden ble endret, med målingene som styrte hva som ble gjort.

## 1. Spørsmålene
1. **Hvorfor to stakkgrensesjekker på den trege stien?** Den frameless utgangen (blad-stien) må gjøre samme sjekk som en innrammet funksjon, ellers trapper et kall ulikt avhengig av om optimalisereren fjernet rammen. Sjekken lå først i funksjonen og var delt av begge stier. Den trege stien gjør i tillegg rammens egen sjekk (etter at `sp` er flyttet). Den siste er strengere (`sp` er lavere), så entry-sjekken var overflødig der. Den kan flyttes til blad-stien uten å endre hva noen sti trapper på: trege sti er uendret fra før D80, blad-stien trapper som før.
2. **Hvorfor kjøres entry-testen to ganger?** Delingen kopierer prefikset, og den originale entry-blokken `E0` beholdt sin egen `br_if`. `S` nås bare når kopien valgte sakte side, og testen er ren, så originalen velger alltid samme side. Når ingen annen blokk grener til `E0`, kan `E0` gå rett til den trege siden.
3. **Kan noen av dem fjernes trygt?** Ja, begge, med vilkårene over. Ingen sjekk er fjernet fra noen sti: en sti som kan trappe på stakken gjør fortsatt nøyaktig den sjekken den gjorde før.
4. **Begrensninger ved prefiks-kopiering.** Bare rene instruksjoner (ingen `load`, selv om en lesing av ubrukt minne ikke har sideeffekter), høyst 8 i prefikset og 4 blokker/8 instruksjoner i kjeden, bare heltall, bare seks parametere, bare den første `br_if`-en i entry-blokken, og bare der den ene siden er en rett kjede som returnerer. Et basistilfelle bak to tester, eller etter en `load`, får ikke fast path. En `load` kunne vært tillatt (samme felle som originalen, samme kode, ingen stores imellom), men ingen måling krever det, så det er ikke gjort.
5. **Kan koden forenkles uten mer registertrykk?** Se 2: den dominerende kostnaden var ikke på den trege stien.

## 2. Kostnad per operasjon (målt)
Alle tall er beste av 30-40 utvalg, på samme maskin, med handlagde ordendringer i den genererte koden (`new_patched`-kroken, ikke committet) eller med den ekte endringen.

| Operasjon | Slik målt | Effekt på `recursion` |
|---|---|---|
| Kompakt AAPCS-ramme (færre instruksjoner i prolog/epilog, −5 på trege sti) | håndlagt omskriving, 6 runder | **ingen** (38,65 vs 38,8 µs) |
| Entry-sjekken på blad-stien | fjernet i håndlagt variant | **ingen** (38,5 vs 38,7 µs) |
| `mov w0, w0` på blad-stien | fjernet i håndlagt variant | **−3,5 µs (−9 %)** |
| Entry-sjekken på trege sti (endring A) | ekte endring, 20 kjøringer | −0,13 µs |
| Entry-testen to ganger (endring B) | ekte endring, 20 kjøringer | −0,23 µs |

Det samme fra et annet hold: tid per kall, `leafloop`/`tree(1,3)` i en sløyfe, AOT mot Rust: bladkall 1,20 ns mot 0,85 ns, `tree(1,3)` (tre kall) 2,46 ns mot 1,93 ns. Gapet mot Rust lå altså i blad-stien, ikke i den trege.

### Hvorfor `mov w0, w0` kostet 9 %
`return i` fra et basistilfelle skrev parameteren fra `x0` til `x0` med en 32-bits `mov`, som nullstiller øvre halvdel og derfor ikke kan elimineres som en registerkopi. Resultatet er operand i neste kalls indeksberegning (høyre barn avhenger av venstre resultat), så instruksjonen ligger på den serielle avhengighetskjeden og legger til én syklus per bladkall. Kostnaden er latens, ikke gjennomstrømning, og det er grunnen til at tre færre instruksjoner på den trege stien ikke ga noe.

Er det trygt å droppe? Backenden antar aldri at øvre halvdel av et `i32`-register er null: `i64.extend_i32_u` og adresseberegning gjør en eksplisitt `mov w, w`, sammenligning og regning bruker w-former. En `i32`-verdi som returneres med skitten øvre halvdel er også gyldig etter plattformens egen ABI (AAPCS64 lar den være uspesifisert), og verten leser `x0` som `i32`. Testen `nothing_depends_on_the_upper_half_of_an_i32` sender inn skitten øvre halvdel til frameless blad og kjeder (som holder parameteren i `x0` selv) og krever riktig svar; en mutasjon som fjerner nullstillingen i `extend_i32_u` får testen til å feile.

## 3. Design (fast path, slow path, størrelse, registertrykk, stakksikkerhet)
- **Fast path.** Fjern selvflyttingen av et resultat som allerede ligger i `x0` (C). Ingen annen endring i blad-stien.
- **Slow path.** (A) Flytt entry-sjekken fra funksjonens start til starten av den frameless utgangen. (B) La `E0` gå rett til den trege siden når ingenting annet grener til den, og fjern den døde blad-siden (`prune`).
- **Kodestørrelse.** `recursion` 61 → 56 ord (B fjerner testen og den døde stien).
- **Registertrykk.** Uendret: ingen nye registre brukes, og delingen forkastes fortsatt hvis den frameless regionen ikke fikk flyktige registre uten spill.
- **Stakksikkerhet.** Hver sti trapper på nøyaktig det den gjorde før: blad-stien på `sp <= grense` før retur, den innrammede stien etter rammeoppsettet.
- **Forkastet:** kompakt ramme (ingen målbar effekt, og en endring i rammelayouten som bryter FP-relative spillslots); fjerning av blad-stiens stakksjekk (ingen målbar effekt, og den ville endret hva som trapper).

## 4. x86-64: kan forbedringene overføres?
Ikke gjort, som bedt. Funn fra `x86_64.rs`:
- **Registre.** `INT_MAP` = `rbx, rsi, rdi, r8, r9, r10, r12, r13, r14`. Alle behandles som callee-saved (D43). `rax, rcx, rdx, r11` er skrap, `r15` er instansen. Flyktige registre må altså tas fra de samme ni: `rsi, rdi, r8, r9, r10` kunne bli flyktige (fem, som på ARM64), og da gjenstår bare fire callee-saved (`rbx, r12, r13, r14`). Det øker spillene for verdier som lever over kall, og effekten kan ikke måles her.
- **Resultatregistre.** `RESULT_REGS = rax, rdx, rcx, rsi, rdi, r8`: resultat 4-6 går i allokerbare registre, og vertsargumentene bruker også `rsi, rdx, rcx, r8, r9`. Flyktige registre er derfor forenlig med dem, men et resultat må skrives etter at flyktige verdier er brukt.
- **Argumenter på stakken (D66).** Parametere ligger på `[rbp+16+8i]`. En frameless inngang (blad og tidlig utgang) måtte lese dem fra `[rsp+8+8i]`, og kopiprefikset måtte laste dem i stedet for å la dem bli i registre. Gevinsten på x86-64 er dermed mindre enn på ARM64 (der parametrene allerede er i `x0`–`x5`), og D66 (argumenter i registre) er en bedre første endring.
- **Teststrategi (må være på plass før noe implementeres).** (1) De eksisterende x86-64-testene i emulatoren (`tests/emu.rs`, `tests/x86.rs`) og spesifikasjonskorpuset gir korrekthet. (2) Differensialtester som `tests/shrink.rs`, kjørt mot emulatoren i stedet for ARM64. (3) Orakeltesten for flyktige registre er plattformuavhengig og kan brukes uendret. (4) Ytelse kan **ikke** måles (D41): den eneste proxyen er antall utførte instruksjoner og minneaksesser i emulatoren, og den bør ikke presenteres som tid.
- **Anbefaling.** Gjør D66 først (argumenter i registre), og vurder frameless blad og tidlig utgang deretter. Uten en måling på ekte maskinvare er det en endring med kjent risiko og ukjent gevinst.
