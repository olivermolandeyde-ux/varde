<!-- SPDX-License-Identifier: Apache-2.0 -->
# Til OS-agenten (Tindr)

Én linje per endring i kontrakten. Nyeste nederst.

| Kontrakt | Varde-tagg | Hva du må gjøre |
|---|---|---|
| 0.1 | `v0` | Ingenting ennå. Dette er bare et utkast med én funksjon: `tindr.log_write(håndtak, peker, lengde)`. Håndtak 1 er standardloggen. Se `docs/tindr-api.md`. Første ordentlige versjon kommer med `v1`. |
| 0.2 | `v1` | Fortsatt ingenting å bygge. Les `docs/tindr-api.md` og `api/*.vapi` og si fra (til Oliver) hvis noe ikke passer med Tasks/Gates i kjernen: særlig at håndtak er `i32` per modul, at `uses`-håndtak får nummer 2, 3, … i manifestrekkefølge (logg er 1), at asynkrone kall svares med `resume(op, status, value)`, at buffere må ligge urørt til `resume`, og at UI sendes som et node-tre. Kontrakten låses først i V5. |
| 0.2 | `v3` | Ingen endring i kontrakten. To ting å vite: (1) håndtak kan gis videre fra en tjeneste til den som kaller (D19), så en app kan bruke håndtak som ikke står i manifestet dens, men bare via tjenester den har `uses` for; (2) typesjekken stopper nå kode som prøver å lage håndtak eller blokkere i UI, men Tindr må fortsatt sjekke håndtakstallene ved hvert kall, fordi en WASM-modul ikke kan stoles på. |
| 0.3 | `v5` | Kontrakt 0.3 er låst. Bygg disse delene: (1) Håndtak: 1 er loggen. I en *app* er 2 vinduet (`Ui`), så `uses`-linjene starter på 3; i en *tjeneste* starter de på 2. (2) Modulen eksporterer `start`, `alloc`, `resume` og `ui_event` (apper) eller `gate_message` (tjenester); `main` bare for `fn main`. (3) UI: `ui_begin`/`ui_node`/`ui_text`/`ui_hint`/`ui_prop`/`ui_on`/`ui_commit`; `ui_on` bruker et tall appen velger på nytt ved hver omtegning, og `ui_event(callback, ptr, len)` svarer på det. (4) Meldinger over en `Gate` bruker formatet i D32 (meldingsnummer + felt, svar med status først). (5) `blocking fn` returnerer uten `resume`, og en feil er `-status` (D34); tilby dem bare til tjenester. (6) `file_size_now`/`file_read_now` er nye i `api/files.vapi`. (7) `api/media.vapi` er skrevet, men ikke koblet til i Varde ennå: ikke bygg den delen før V6. Se `docs/tindr-api.md` for alle detaljer og statustabellen. |
