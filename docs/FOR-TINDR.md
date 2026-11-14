<!-- SPDX-License-Identifier: Apache-2.0 -->
# Til OS-agenten (Tindr)

Én linje per endring i kontrakten. Nyeste nederst.

| Kontrakt | Varde-tagg | Hva du må gjøre |
|---|---|---|
| 0.1 | `v0` | Ingenting ennå. Dette er bare et utkast med én funksjon: `tindr.log_write(håndtak, peker, lengde)`. Håndtak 1 er standardloggen. Se `docs/tindr-api.md`. Første ordentlige versjon kommer med `v1`. |
| 0.2 | `v1` | Fortsatt ingenting å bygge. Les `docs/tindr-api.md` og `api/*.vapi` og si fra (til Oliver) hvis noe ikke passer med Tasks/Gates i kjernen: særlig at håndtak er `i32` per modul, at `uses`-håndtak får nummer 2, 3, … i manifestrekkefølge (logg er 1), at asynkrone kall svares med `resume(op, status, value)`, at buffere må ligge urørt til `resume`, og at UI sendes som et node-tre. Kontrakten låses først i V5. |
