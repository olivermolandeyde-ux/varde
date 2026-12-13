<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Developing Varde

This page is for people changing the compiler, the engine or the host
contract. The language itself is described in `docs/guide-en.md` and
`docs/spec.md`.

## Layout

| Path | What it is |
|---|---|
| `crates/varde-syntax` | lexer, parser, AST, formatter, error catalogue, `.vapi` reader |
| `crates/varde-types` | name resolution, type inference, capability and blocking checks |
| `crates/varde-ir` | lowering to a WASM-shaped IR, runtime helpers, optimisations |
| `crates/varde-wasmgen` | IR → WebAssembly bytes |
| `crates/varde-wasm` | our own decoder, validator and interpreter (`no_std` + `alloc`) |
| `crates/varde-aot` | WASM → x86-64/ARM64 (`no_std` + `alloc`) |
| `crates/varde-rt` | contract constants and the runtime layout Tindr relies on |
| `crates/varde-host-mock` | deterministic host: text UI, temp files, fake network, services |
| `crates/varde-cli` | `varde build/run/check/fmt/pkg/lsp`, JSON, packages |
| `crates/varde-selfhost` | the compiler compiled to `wasm32-wasip1`, with a memory ABI |
| `std/` | the standard library, written in Varde |
| `api/*.vapi` | host functions a Varde app may call (contract) |
| `examples/` | runnable examples, each with a hand-written `.expected` |
| `tests/` | parser/type-check cases, `.wast` spec corpus, run programs |
| `templates/app/` | the app template |

## Commands

```sh
just check   # fmt, clippy -D warnings, build, all fast tests
just test    # check + bare-metal (no_std) builds
just ci      # test + fuzz smoke test + benchmarks + slow tests + selfhost
just fuzz    # longer mutation run (release)
just bench   # compiler and AOT benchmarks against Rust
just slow    # tests too slow for every run
just selfhost
```

Every test command has a timeout. `just ci` takes several minutes; run it in
the background and read the log.

`just nostd` builds `varde-rt`, `varde-wasm` and `varde-aot` for
`x86_64-unknown-none` and `aarch64-unknown-none`. Those crates go into Tindr
and must not depend on `std` or third-party code. Varde itself has no
third-party dependencies; `docs/third-party.md` records the spec corpus as
data.

## The host contract

`docs/tindr-api.md` and `api/*.vapi` describe every host function. A host
handle is a capability: code without the handle does not compile. The contract
has a version (`varde_rt::CONTRACT_VERSION`); every change gets a new version
and a line in `docs/FOR-TINDR.md` saying what the OS agent must do. The mock
host implements the contract for tests; it is the reference for Tindr.

Hot reload requires the same data layout, global types, import signatures and
function shapes; `App::reload` refuses a module that does not match. Callback
ids carry a 32-bit picture number (contract 0.8) so an old event cannot hit a
new handler.

## Self-hosting ABI (V9)

`crates/varde-selfhost` is a `cdylib` built for `wasm32-wasip1`:

```sh
cargo build -p varde-selfhost --release --target wasm32-wasip1
```

The module has no file system. The host writes UTF-8 source into
`varde_input_ptr()` (capacity `varde_input_capacity()`, 4 MiB), calls
`varde_compile(len)` and reads:

| Export | Meaning |
|---|---|
| `varde_compile(len) -> status` | 0 = module ready, 1 = source errors, 2 = bad input |
| `varde_result_ptr()` / `varde_result_len()` | the `.wasm` module bytes |
| `varde_error_ptr()` / `varde_error_len()` | UTF-8 diagnostics (English) |
| `varde_input_ptr()` / `varde_input_capacity()` | the input buffer |

The only import the compiler actually calls is
`wasi_snapshot_preview1.random_get` (Rust's `HashMap` seed). A host must
provide it or return an error; the test host uses a deterministic generator so
two builds of the same source are byte-identical. Buffers are reused by the
next call.

`just selfhost` builds the module and runs `crates/varde-cli/tests/selfhost.rs`
on `varde-wasm`: every example is compiled through the module, compared byte
for byte with the native compiler, and its output is run and checked against
`.expected`. The tests are `#[ignore]` because they need the WASI artifact.

This is self-hosting in the sense of the roadmap: the compiler is compiled to
WASM and runs on our own engine. It is not a bootstrap of a Varde-written
compiler; see D72.

## Changing the language

1. Write the rule in `docs/spec.md` and decide the choice in
   `docs/decisions.md`.
2. Add parser/type-check cases under `tests/`; add an example under
   `examples/` if it is a language feature.
3. Lower it in `varde-ir`, emit it in `varde-wasmgen`, and run it in
   `varde-wasm`.
4. Run `just check`, then `just ci`. Do not weaken a test to get green. Put
   temporary limits in `docs/STUBS.md`.

Error messages live in one catalogue with English text, a code and Norwegian
translation; `--lang no`/`VARDE_LANG=no` selects it. Parser and formatter
fuzzing must stay clean.

## Releases

One branch per milestone, small commits, tag `vN` after `just ci` is green and
`docs/reports/vN.md` grades every task at least 4. Update `docs/STATE.md` and
`docs/journal.md` before ending a round.

## V10 status: the compiler is written in Varde and builds itself

The Varde compiler lives in `compiler/*.varde` (51 files, about 33 500 lines)
with the unit `selfhost/unit.varde`. For every source it gives the same
WebAssembly module as the Rust compiler byte for byte, or the same diagnostic
(`docs/reports/v10.5.md`, `docs/reports/v10.6.md`). `just bootstrap` (or
`varde bootstrap` from the repository root) runs the chain: stage0 (Rust) builds
stage1, the `VardeKompilator` unit; stage1 runs on `varde-wasm` through the V9
memory ABI and builds stage2; stage2 builds stage3. The criterion is
`stage1 == stage2 == stage3` (964 170 bytes; D140), after which stage3 compiles the
test corpus like Rust. One stage takes about 7 minutes. `varde build` still runs
the Rust compiler. See `docs/milestones/v10.7.md` and `docs/reports/v10.7.md`.

V10 is split into V10.1–V10.8 (see `docs/analysis/v10-selfhost.md`). Only
V10.0, the analysis, exists. The compiler is still Rust; there is no Varde
lexer, parser, type checker or code generator yet. V10.1 has started: `File.skrivBytes` now writes raw bytes. `File.lesBytes`,
`String.fraBytes`, a `kompilator` unit that emits the V9 memory ABI (returning `enum Kompileringsresultat { ok([UInt8]) feil(String) }`; status 0/1/2; legacy `-> [UInt8]` accepted until V10.5, see D78),
multi-file packages and a bootstrap harness skeleton remain. `just bootstrap` does not exist and must not be claimed until
stage2 and stage3 are byte-identical.
