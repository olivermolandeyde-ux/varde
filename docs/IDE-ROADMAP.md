<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Varde IDE – veikart fra 1.0 til 4.0

En **IDE** (integrert utviklingsmiljø) er ett program der man gjør alt arbeidet med
kode: skriver den, ser feilene, bygger, kjører og tester. Varde IDE skal være det
naturlige stedet å lage Varde-apper og -tjenester for Tindr.

Merkene **vedtatt**, **planlagt mål** og **åpent spørsmål** betyr det samme som i
`docs/ROADMAP.md`.

## Når skjer dette? (vedtatt)

- IDE-arbeidet startes **ikke** før V14. IDE 1.0 er en del av V14 i `docs/ROADMAP.md`.
- IDE-arbeidet går **aldri** foran V10 (self-hosting).
- Hver IDE-versjon får en egen plan med tester i `docs/milestones/` før arbeidet starter.

Det som står under, er **planlagte mål**. Ingen tekniske detaljer er bestemt.

## Det som finnes allerede

Noen byggesteiner er laget i V8 (i Rust) og kan brukes senere:
- en språkserver (LSP) med fullføring, «gå til definisjon» og feilmeldinger;
- en protokoll for hot reload, altså å bytte kode i en app som kjører;
- pakkeformatet `.tindrapp`;
- en falsk Tindr-vert (`varde-host-mock`) som tegner en app som et tekst-tre. Den kan
  bli et utgangspunkt for en simulator.

---

## IDE 1.0 – Det grunnleggende

**Hva er dette?** En editor som forstår Varde, med det man trenger for å lage et
prosjekt fra start til slutt:
- **Kodeeditor:** der man skriver koden, med farger og hjelp.
- **Prosjektstruktur:** oversikt over filene og mappene i prosjektet.
- **LSP:** språkserveren som gjør at editoren forstår koden. Den gir autofullføring,
  feilmeldinger og informasjon mens man skriver.
- **Bygging, kjøring og testing:** én knapp for hver, uten å gå til et eget vindu.
- **Feilmeldinger og diagnostikk:** feilene vises i koden, med forklaring og forslag
  til retting.

**Hvorfor?** Dette er minimumet for å jobbe effektivt. Uten det må utvikleren veksle
mellom mange separate verktøy.

**Ferdig når?** Ikke bestemt. Skrives i milepælsplanen for V14.

**Etterpå:** IDE 2.0.

## IDE 2.0 – Profesjonelt arbeid

**Hva er dette?**
- **Debugger:** stopp programmet og se verdiene, steg for steg.
- **Profiler:** se hvor programmet bruker tid og minne.
- **Refaktorering:** trygge, automatiske endringer i koden, som å gi en funksjon nytt
  navn overalt der den brukes.
- **Git-integrasjon:** se endringer, lagre versjoner og samarbeide, rett i IDE-en.
  (Git er verktøyet som holder styr på historikken i koden.)
- **Pakkehåndtering:** finne, legge til og oppdatere pakker.

**Hvorfor?** Større prosjekter og flere utviklere trenger disse verktøyene.

**Ferdig når?** Ikke bestemt.

**Etterpå:** IDE 3.0.

**Avhenger av:** debugger og profiler fra V12, og pakkesystemet fra V13.

## IDE 3.0 – Se appen mens du lager den

**Hva er dette?**
- **Live Preview:** appen vises ved siden av koden og oppdateres mens man skriver.
- **Visuell inspeksjon av UI:** klikk på noe i appen og se hvilken kode som lager det.
- **Hot reload:** endringer i koden vises i appen som kjører, uten omstart og uten at
  tilstanden går tapt.
- **Tindr-simulator:** prøv appen slik den vil oppføre seg på Tindr, uten en
  Tindr-maskin.

**Hvorfor?** Det gjør det mye raskere å lage gode brukergrensesnitt.

**Ferdig når?** Ikke bestemt.

**Etterpå:** IDE 4.0.

## IDE 4.0 – Tilpasning og økosystem

**Hva er dette?**
- **Plugins og extensions:** andre kan lage tillegg som utvider IDE-en.
- **Temaer og tilpasning:** farger, oppsett og snarveier etter eget ønske.
- **Integrert dokumentasjon:** forklaringer og eksempler rett i editoren.
- **Prosjektmaler:** start et nytt prosjekt, for eksempel en app eller en tjeneste,
  med alt satt opp.

**Hvorfor?** Et levende fellesskap rundt verktøyet gjør det bedre over tid.

**Ferdig når?** Ikke bestemt.

## Åpne spørsmål

| Spørsmål | Må avklares før |
|---|---|
| Hva IDE-en bygges med: en Varde-app på Tindr, et skrivebordsprogram, et tillegg til en eksisterende editor, eller flere av disse | IDE 1.0 |
| Hvilke plattformer IDE-en skal kjøre på | IDE 1.0 |
| Når IDE 2.0–4.0 kommer i forhold til V14 og V15 | etter IDE 1.0 |
| Om Tindr-simulatoren bygges på `varde-host-mock` eller på Tindr selv | IDE 3.0 |
