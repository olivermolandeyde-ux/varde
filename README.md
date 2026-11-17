<!-- SPDX-License-Identifier: Apache-2.0 -->
# Varde

Varde is the application language of Tindr: one language for apps (UI) and
services (backend), compiled to WebAssembly. The compiler is written in Rust;
apps run on Varde's own WASM engine. Varde 1.0 is tagged `v9`.

```sh
just check     # format, clippy, build, fast tests
just ci        # everything, including the compiler on our own engine
```

- `docs/guide-en.md` / `docs/guide-no.md` – language guide
- `docs/spec.md` – grammar and normative rules
- `docs/developing-en.md` / `docs/developing-no.md` – compiler and ABI
- `docs/tindr-api.md` – host contract
- `examples/` – runnable programs
- `templates/app/` – app template

Varde er applikasjonsspråket til Tindr: ett språk for apper (UI) og tjenester
(backend), kompilert til WebAssembly. Kompilatoren er skrevet i Rust, og appene
kjører på Vardes egen WASM-motor. Varde 1.0 er tagget `v9`.
