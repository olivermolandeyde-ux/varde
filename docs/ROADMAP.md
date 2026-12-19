<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Varde – veikart fra V10 til V15

Dette dokumentet er den langsiktige planen for Varde. Det er skrevet slik at alle kan
forstå det, også uten IT-bakgrunn. De tekniske detaljene står i egne dokumenter, og
dette dokumentet peker dit i stedet for å gjenta dem.

**Les dette først hvis du er ny:**
1. `AGENTS.md` – reglene for hvordan arbeidet gjøres.
2. `docs/STATE.md` – hvor vi er akkurat nå, og den neste konkrete oppgaven.
3. Dette dokumentet – hvor vi skal.

## Hva er Varde?

Varde er et programmeringsspråk, altså et språk mennesker skriver instruksjoner til
datamaskinen i. Det er laget for operativsystemet **Tindr**, slik Swift er laget for
Apples systemer. Med Varde skal man kunne lage både apper (det brukeren ser og trykker
på) og tjenester (programmer som jobber i bakgrunnen).

En **kompilator** er programmet som oversetter Varde-kode til noe maskinen kan kjøre.
I dag er Varde-kompilatoren skrevet i språket Rust.

## Slik leser du merkene

Alt i dette dokumentet har ett av tre merker, slik at forslag aldri blandes med
bestemte krav:

| Merke | Betyr |
|---|---|
| **Vedtatt** | Bestemt. Står i `AGENTS.md`, `docs/decisions.md` eller en godkjent milepælsplan. Endres bare med en ny, skriftlig beslutning. |
| **Planlagt mål** | Oliver har satt målet, men de tekniske detaljene er ikke bestemt. De skrives først i en milepælsplan når arbeidet starter. |
| **Åpent spørsmål** | Ikke bestemt. Må avklares før arbeidet som avhenger av det kan starte. |

## Rekkefølge og regler (vedtatt)

- Milepælene tas i rekkefølge. Ingen milepæl hoppes over.
- **(Historie, V10 og V11 er ferdige.)** V10 kom først; V11 startet ikke før V10 var ferdig og bevist med tester.
- IDE-arbeid (se `docs/IDE-ROADMAP.md`) startes ikke før V14, og aldri foran V10.
- **Fart.** Oliver vil at Varde skal være veldig raskt (6. desember 2026). Første arbeid
  etter at V10 er ferdig og bevist, er å gjøre Varde raskere: kompilatoren og koden den
  lager. Trege steder som oppdages underveis i V10, føres i D102 (`docs/decisions.md`).
- «Ferdig» betyr at automatiske tester beviser det, ikke at noen sier det.
- Tester svekkes, hoppes over eller slettes aldri for å få grønt.
- Før hver milepæl skrives en plan i `docs/milestones/`. Etter hver milepæl skrives en
  rapport i `docs/reports/`.

## Hvor er vi nå?

Kort fortalt: V0–V11 er levert (dokumentasjonen i V11 er ikke vurdert til 5, se `docs/reports/v11.md`). Varde 1.0 er tagget som `v9`, og `v10` (Varde kompilerer
seg selv) er tagget. V12 (utviklerverktøy) og V13 (pakkeøkosystem) er levert; neste er V14. Den nøyaktige statusen og den neste
oppgaven står alltid i `docs/STATE.md`. Dette dokumentet oppdateres bare når en
milepæl er ferdig eller planen endres.

## Små ord som brukes mye

- **Kompilator:** programmet som oversetter kildekode til et kjørbart program.
- **Self-hosting:** at et språks kompilator er skrevet i språket selv og kan kompilere
  seg selv. Det er et bevis på at språket er modent nok til å bygge store, krevende
  programmer.
- **Stage0, stage1, stage2:** trinnene i self-hosting. Stage0 er den gamle
  Rust-kompilatoren. Den bygger stage1, som er Varde-kompilatoren. Stage1 bygger så
  seg selv (stage2), og stage2 bygger seg selv igjen (stage3). Er stage2 og stage3
  helt like, er det bevist at kompilatoren står på egne ben.
- **Lexer:** første trinn i kompilatoren. Den deler teksten opp i ord og tegn, som
  `fn`, `main` og `(`.
- **Parser og AST:** parseren leser ordene og finner strukturen i programmet, omtrent
  som å finne setningsledd i en setning. Resultatet er et tre, AST-en (abstrakt
  syntakstre).
- **Typesjekk:** kontrollerer at programmet henger sammen. Man skal for eksempel ikke
  kunne legge sammen et tall og en tekst ved et uhell.
- **Backend:** den siste delen av kompilatoren, som skriver ferdig maskinkode.
- **WebAssembly (WASM):** et kompakt, sikkert kodeformat som Varde oversettes til.
  Tindr kjører det.
- **Differensialtest:** vi kjører den nye Varde-koden og den gamle Rust-koden på de samme
  filene og krever helt likt resultat.

## V0–V9: grunnmuren (ferdig)

**Status: ferdig; Varde 1.0 er `v9` (taggene `v0`–`v9` fins i den opprinnelige klonen, bare `v10` er pushet til GitHub).** Her ble språket, kompilatoren (i Rust),
standardbiblioteket, UI-syntaksen, en egen WebAssembly-motor, oversetting til
maskinkode for x86-64 og ARM64, og de første verktøyene laget: språkserver,
formatterer, pakker og hot reload. Detaljer står i `docs/milestones/v0.md`–`v9.md` og
`docs/reports/`.

---

## V10 – Varde kompilerer seg selv (ferdig)

**Status: ferdig** (tag `v10`, rapport `docs/reports/v10.md`). Detaljplan: `docs/milestones/v10.md`. Delplaner:
`docs/milestones/v10.2.md` og `docs/milestones/v10.3.md`.

**Hva er dette?** Hele kompilatoren skrives på nytt i Varde. Til slutt skal
Varde-kompilatoren kunne kompilere sin egen kildekode, uten hjelp fra
Rust-kompilatoren.

**Hvorfor trenger Varde det?**
- Det beviser at språket tåler et stort og krevende program.
- Varde blir uavhengig av Rust-kompilatoren.
- Svakheter i språket blir funnet, fordi vi selv må bruke det til noe stort.

**Hva skal vi oppnå?** Kompilatoren skal være skrevet i Varde, kompilere alle
eksempler og testprogrammer riktig, og kompilere seg selv. Det skal ikke være en
Rust-kompilator gjemt bak et Varde-grensesnitt (vedtatt, D75).

**Hvordan vet vi at det er ferdig? (vedtatt)**
- `just bootstrap` fra en ren kopi av koden gir stage1, stage2 og stage3, og stage2 og
  stage3 er helt like, byte for byte.
- Varde-kompilatoren kompilerer alle programmer i `tests/run` og alle 22 eksempler med
  riktig utdata.
- Ingen skjult kobling til Rust-kompilatoren.
- Feil i kildekoden gir riktig feilkode, linje og kolonne.
- Ingen minnelekkasjer, og ytelseskravene fra V7 holder fortsatt.

**Delmilepæler (rekkefølgen er vedtatt):**

| Del | Hva | Status |
|---|---|---|
| V10.0 | Analyse: hva må til? | ferdig |
| V10.1a | Fundament: lese og skrive bytes, kompilator-grensesnitt, flerfilsprosjekter | ferdig |
| V10.2 | **Lexer** i Varde | ferdig |
| V10.3 | **Parser og AST** i Varde | ferdig (rapport: `docs/reports/v10.3.md`) |
| V10.4 | **Typesjekk** i Varde | ferdig (rapport: `docs/reports/v10.4.md`) |
| V10.5 | **IR og backend** i Varde: kjernen av språket til WebAssembly | ferdig (rapport: `docs/reports/v10.5.md`) |
| V10.1b | «Hello»-porten: Varde-kompilatoren bygger sitt første program. Krever V10.2–V10.5 | oppfylt i V10.6 (D136): enheten lavert av Varde er lik Rusts |
| V10.6 | Hele språket: apper, tjenester, async, protokoller, comptime | ferdig (rapport: `docs/reports/v10.6.md`) |
| V10.7 | Selvkompilering: stage1 → stage2 → stage3, og stage2 = stage3 | ferdig (rapport: `docs/reports/v10.7.md`) |
| V10.8 | Herding: ren checkout, full CI, begge arkitekturer, dokumentasjon, V10-tagg | ferdig (rapport: `docs/reports/v10.md`; tagg `v10`) |

**V10.3 i detalj.** Parseren bygges i ti trinn (planens §12):

| Trinn | Hva | Status |
|---|---|---|
| 3.0 | Grunnlinje, beslutninger og prøver av dagens kompilator | ferdig |
| 3.1 | AST-skjema, dumpere, kontroller og skjemalås | ferdig |
| 3.2 | Tallverdier og feilkoden E0006 | ferdig |
| 3.3 | Parserkjerne, feilkatalog og `lex_range` | ferdig |
| 3.4 | Grammatikken inne i funksjoner | ferdig |
| 3.5 | Deklarasjoner, medlemmer og enheter | ferdig |
| 3.6 | Gjenoppretting etter feil og diagnostikk | ferdig |
| 3.7 | Full differensialtest mot Rust | ferdig |
| 3.8 | Fuzzing og robusthet | ferdig |
| 3.9 | Port og rapport | ferdig |

**V10.4 i detalj.** Typesjekken skrives i Varde i ti trinn. Planen er `docs/milestones/v10.4.md`. Typesjekken er kompilatorens kontrollør: den finner ut hva hvert navn betyr og hvilken type hver verdi har, og den sier fra om feil. Den skal gi nøyaktig samme svar og samme feilmeldinger som Rust-versjonen.

| Trinn | Hva | Status |
|---|---|---|
| 4.0 | Grunnlinje og prøver av dagens kompilator | ferdig |
| 4.1 | Kontrakt, dumper og feilkatalog | ferdig |
| 4.2 | Typer og sorterte tabeller | ferdig |
| 4.3 | Navn og deklarasjoner | ferdig |
| 4.4 | Funksjonskropper og typeslutning | ferdig |
| 4.5 | Alle uttrykk, kall og mønstre, og hele sjekken | ferdig |
| 4.6 | Feilsiden: alle feilfilene, håndtak (capabilities), async og UI | ferdig |
| 4.7 | Full sammenligning med Rust, og kompilatoren sjekker seg selv | ferdig |
| 4.8 | Fuzzing og robusthet | ferdig |
| 4.9 | Port og rapport | ferdig |

**Hva kom etterpå?** Først et arbeid for å gjøre Varde raskere (se «Rekkefølge og
regler»), så V11. Begge er gjort, bortsett fra restlisten i `docs/milestones/v11-ytelse.md`.

---

## V11 – Et modent programmeringsspråk

**Status: ferdig** (rapport: `docs/reports/v11.md`; kravene står i `docs/milestones/v11.md`).

**Hva er dette?** En gjennomgang av selve språket, så det blir helt og konsekvent.

**Hvorfor trenger Varde det?** Når kompilatoren er skrevet i Varde, vet vi hvor
språket er godt og hvor det er klønete. Et modent språk har klare regler som ikke
overrasker, slik at programmer skrevet i dag også virker i morgen.

**Hva skal vi oppnå?**
- En komplett og gjennomtenkt språkspesifikasjon: hva som er lov, og hva det betyr.
- Et modent typesystem.
- Tydelige språkregler.
- Gode feilmeldinger, på norsk og engelsk, med forslag til retting.
- Gjennomtenkt feilhåndtering.
- Gjennomtenkt minnehåndtering og sikkerhet.

**Hvordan vet vi at det er ferdig?** Kriteriene står i `docs/milestones/v11.md`;
hver post har automatiske tester, og fersk underagent har vurdert hver kategori
(se `docs/reports/v11.md`; der står også hva dokumentasjonsvurderingen ga).

**Hva kommer etterpå?** V12, utviklerverktøy.

**Avklart i V11:**
- Hvilke svakheter fra V10 som ble rettet, står i `docs/milestones/v11.md` og
  `docs/reports/v11.md`; resten står i `docs/STUBS.md`.
- Hvordan endringer i språket skal håndteres uten å ødelegge eksisterende programmer
  (versjonering av språket). Markøren `#versjon N` finnes fra V11.12 (D166); hva en
  eldre versjon betyr avgjøres når et språkbrudd kommer.

---

## V12 – Utviklerverktøy

**Status: levert** (`docs/milestones/v12.md`, `docs/reports/v12.md`, D172–D178). Verktøyene er
skrevet i Rust; VS Code-utvidelsen er ikke kjørt i VS Code.

**Hva er dette?** Verktøyene en utvikler bruker hver dag:
- **LSP (språkserver):** gjør at kodeeditorer forstår Varde-kode og hjelper mens man
  skriver, med autofullføring, feilmeldinger og informasjon om koden. Finnes
  (`varde lsp`: symboler, referanser, omdøping, formatering, signaturhjelp, farger).
- **Formatterer:** ordner koden i en fast, ryddig stil automatisk (`varde fmt`). Finnes.
- **Debugger:** lar utvikleren stoppe programmet underveis og se hva som skjer, steg for
  steg. Finnes på funksjonsnivå (`varde debug`, `varde dap`).
- **Profiler:** måler hvor programmet bruker tid og minne, så man finner det som er
  tregt. Finnes for instruksjoner per funksjon (`varde profile`), ikke for minne.
- **Editorintegrasjon:** at alt dette virker godt i vanlige kodeeditorer. Finnes for VS Code
  (`editors/vscode/`, ikke kjørt i VS Code).

**Hvorfor trenger Varde det?** Et språk er bare så godt som verktøyene rundt det. Uten
gode verktøy tar det lengre tid å finne og rette feil.

**Hva skal vi oppnå?** At det er raskt og trygt å skrive, lese og rette Varde-kode.

**Hvordan vet vi at det er ferdig?** Kriteriene og testene står i `docs/milestones/v12.md`.

**Hva kommer etterpå?** V13, pakkeøkosystem (levert).

**Avgjort (D172):** verktøyene blir i Rust, og VS Code er første editor.

---

## V13 – Pakkeøkosystem

**Status: levert på gren `v10` (D179, `docs/reports/v13.md`).** Registeret er en mappe; nettverksregister er ikke bygd (`docs/STUBS.md`).

**Hva er dette?** Et system for å dele kode. En **pakke** er et ferdig stykke kode
andre kan bruke, for eksempel et bibliotek for datoer. En **pakkebehandler** henter
pakkene man trenger, i riktig versjon.

**Hva skal vi oppnå?**
- En pakkebehandler.
- Avhengigheter: en pakke kan bruke andre pakker.
- Versjonering: man vet nøyaktig hvilken versjon som brukes, og oppgraderinger er trygge.
- Et register (levert som en mappe i V13; et nettverksregister er ikke bygd), altså et felles sted der Varde-pakker publiseres og hentes.

**Hvorfor trenger Varde det?** Uten pakker må alle skrive alt selv. Et økosystem gjør
at folk kan bygge på hverandres arbeid.

**Hvordan vet vi at det er ferdig?** Kriteriene står i `docs/milestones/v13.md`.

**Hva kommer etterpå?** V14.

**Åpne spørsmål (D179 svarte for en mappe; resten gjelder et nettregister):**
- Hvor registeret skal ligge, og hvem som driver det.
- Hvordan pakker sjekkes for sikkerhet, og hvordan Tindrs rettighetsmodell (håndtak)
  gjelder for pakker.
- Modellen i D65 er beskrevet, men ikke bygd. Den ble vurdert på nytt i V13: pakker er kildekode og kan ikke ha `uses`.

---

## V14 – Avanserte språkfunksjoner og Varde IDE 1.0

**Status: planlagt mål.**

**Hva er dette?** To ting:
1. Flere avanserte muligheter i språket. Hvilke er ikke bestemt.
2. **Varde IDE 1.0.** En IDE er et komplett utviklingsmiljø, altså ett program der man
   skriver, bygger, kjører og tester kode. Planen står i `docs/IDE-ROADMAP.md`.

**Hvorfor trenger Varde det?** Når språket og verktøyene er modne, blir et samlet
utviklingsmiljø det som gjør Varde lett å ta i bruk.

**Hvordan vet vi at det er ferdig?** Ikke bestemt. Skrives i `docs/milestones/v14.md`.

**Hva kommer etterpå?** V15.

**Åpne spørsmål:**
- Hvilke avanserte språkfunksjoner som er verdt det. Regelen fra V10 gjelder: ingen
  språkfunksjoner uten et dokumentert behov.

---

## V15 – Klar for produksjon

**Status: planlagt mål.**

**Hva er dette?** At Varde er stabilt og pålitelig nok for seriøs bruk i store
prosjekter.

**Hva skal vi oppnå?**
- Kvalitetssikring: grundig testing av alt.
- Ytelse: raske programmer og rask kompilering.
- Stabilitet: få feil, og ingen overraskelser.
- Dokumentasjon: komplett for både nybegynnere og eksperter.
- Langsiktig kompatibilitet: kode skrevet i dag skal virke i fremtidige versjoner.

**Hvorfor trenger Varde det?** Folk og bedrifter bygger bare viktige ting på et språk
de kan stole på over tid.

**Hvordan vet vi at det er ferdig?** Ikke bestemt. Skrives i `docs/milestones/v15.md`.

**Hva kommer etterpå?** Ikke bestemt.

---

## Samlet liste over åpne spørsmål

| Spørsmål | Må avklares før |
|---|---|
| Hva en eldre språkversjon (`#versjon N`) betyr når et språkbrudd kommer | første språkbrudd |
| Om verktøyene (LSP, formatterer, pakker) skal skrives om i Varde | V12 (D172: nei, Rust) |
| Hvilke editorer som støttes først | V12 (D172: VS Code) |
| Pakkeregister: hvor, hvem, og sikkerhetsmodell | V13 (D179: en mappe, sjekksummer; et nettregister er ikke bestemt) |
| Hvilke avanserte språkfunksjoner som kommer i V14 | V14 |
| Hva IDE-en bygges med, og når IDE 2.0–4.0 kommer (se `docs/IDE-ROADMAP.md`) | V14 |
| Når `STATUS: DONE` skal settes, når V9 ikke lenger er sluttmålet | Oliver avgjør |

## Hvor står hva? (dokumentkart)

| Dokument | Innhold |
|---|---|
| `AGENTS.md` | Arbeidsregler for den som utvikler, menneske eller AI |
| `docs/STATE.md` | Nåværende status og neste konkrete oppgave |
| `docs/ROADMAP.md` | Dette dokumentet: hele planen V10–V15, enkelt forklart |
| `docs/IDE-ROADMAP.md` | Planen for Varde IDE 1.0–4.0 |
| `docs/milestones/` | Detaljerte, tekniske planer per milepæl, med tester |
| `docs/decisions.md` | Tekniske beslutninger (D1, D2 …) med begrunnelse |
| `docs/journal.md` | Utviklingshistorikk: hva som ble gjort, og bevisene |
| `docs/reports/` | Rapport og karakterer etter hver milepæl |
| `docs/STUBS.md` | Kjente hull og midlertidige løsninger |
| `docs/spec.md` | Språkspesifikasjonen (teknisk, på engelsk) |
| `docs/guide-no.md`, `docs/guide-en.md` | Språkguide for de som skal skrive Varde |
| `docs/FOR-TINDR.md` | Hva Tindr-utviklerne må vite om endringer i kontrakten |
