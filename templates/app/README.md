<!-- SPDX-License-Identifier: Apache-2.0 -->
# Varde app template

A small Teller app. It uses the `Log` handle and the window that every app
gets. `@tilstand` is local state; changing it redraws the view.

## Build

```sh
# A bare WebAssembly module for Tindr or the mock host:
varde build main.varde -o teller.wasm

# A .tindrapp package with manifest and varde.lock:
varde pkg main.varde -o teller.tindrapp
```

Check the source without building:

```sh
varde check main.varde
```

## Change it

- Add a capability with `uses navn: Files` (or `Net`, `Clock`, `Camera`, …)
  and declare a matching `import` when the type lives in `std/`.
- Move blocking work (file reads, number crunching) to a `tjeneste`; UI code
  cannot call a `blocking fn`.
- Reusable views are `komponent Navn(...) { vis { ... } }`.

The contract version is in `docs/tindr-api.md`; the compiler's WASM ABI is in
`docs/FOR-TINDR.md`.

---

# Varde app-mal (norsk)

En liten Teller-app med `Log`-håndtaket og vinduet som alle apper får.
`@tilstand` er lokal tilstand, og en endring tegner visningen på nytt.

```sh
varde build main.varde -o teller.wasm
varde pkg main.varde -o teller.tindrapp
```

Legg til rettigheter med `uses navn: Files` (eller `Net`, `Clock`, `Camera` …).
Flytt blokkerende arbeid til en `tjeneste`; UI-kode kan ikke kalle en
`blocking fn`. Gjenbrukbare visninger er `komponent Navn(...) { vis { ... } }`.
