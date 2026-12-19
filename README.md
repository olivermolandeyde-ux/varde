<!-- SPDX-License-Identifier: LicenseRef-VTL-1.0 -->
# Varde

Varde is a programming language for apps and system services on **Tindr**, an
operating system under development. The compiler is written in Rust and
produces WebAssembly. Varde also contains its own WebAssembly engine
(decoder, validator, interpreter) and its own ahead-of-time (AOT) compiler from
WebAssembly to x86-64 and ARM64 machine code. None of this is built on another
language's compiler or engine: no code is copied from rustc, Swift, wasmtime,
wasmer, V8 or similar, and the repository has **no third-party dependencies**
(see [docs/third-party.md](docs/third-party.md)).

```varde
// examples/02_hei.varde
fn main() {
    print("Hei, verden!")
}
```

*Norsk sammendrag nederst.*

## Contents
1. [Goals and design](#1-goals-and-design)
2. [Status](#2-status)
3. [Architecture](#3-architecture)
4. [Platforms, backends and what is verified](#4-platforms-backends-and-what-is-verified)
5. [Repository structure](#5-repository-structure)
6. [Requirements](#6-requirements)
7. [Installation and setup](#7-installation-and-setup)
8. [Build and run](#8-build-and-run)
9. [Testing guide](#9-testing-guide)
10. [Testing on an Intel PC](#10-testing-on-an-intel-pc)
11. [Contributing](#11-contributing)
12. [License](#12-license)

## 1. Goals and design

One language for the app (UI) and the service (backend). The goals are written
down in [AGENTS.md](AGENTS.md) and specified in [docs/spec.md](docs/spec.md):

- **Capabilities in the type system.** Files, network, camera and the like need
  handle types; code without the handle does not compile.
- **One language for frontend and backend:** `app`, `vis`, `@tilstand` for UI,
  `tjeneste` for services with messages and automatic restart.
- **No blocking calls in UI code.** `async`/`await` is built in, and blocking is
  a compile error.
- **Memory safety without a garbage collector:** value types and reference
  counting.
- **UTF-8 everywhere,** `æøå` allowed in names, English keywords with an
  optional Norwegian alias mode, error messages in Norwegian and English.
- **Fast compilation and AOT code within 2x of equivalent Rust** (goal; see
  [section 4](#4-platforms-backends-and-what-is-verified) for what has actually
  been measured).

Design ideas come from Swift, Rust, Kotlin, React, Go, Erlang and Zig; ideas
only, no code. Tindr's kernel and drivers stay in Rust; Varde apps run in a
WebAssembly sandbox that Tindr translates to machine code.

A small example in the target syntax:

```varde
app Teller {
    @tilstand var antall = 0
    vis {
        Kolonne(avstand: .m) {
            Tekst("Trykk: \(antall)")
            Knapp("Øk") { antall += 1 }
        }
    }
}
```

## 2. Status

The authoritative sources are [docs/STATE.md](docs/STATE.md) (current state),
[docs/journal.md](docs/journal.md) and the per-milestone
[reports](docs/reports/). The long-term plan (V10–V15) is in
[docs/ROADMAP.md](docs/ROADMAP.md) and the IDE plan in
[docs/IDE-ROADMAP.md](docs/IDE-ROADMAP.md), both in plain Norwegian.

| Milestone | Content | State |
|---|---|---|
| V0–V9 | foundation, spec, syntax, types, codegen, standard library and UI, own WASM engine, AOT for x86-64 and ARM64, tooling (LSP, packages, hot reload), "Varde 1.0" | done; Varde 1.0 is `v9` (the tags `v0`…`v9` exist in the original clone, only `v10` has been pushed to this GitHub repository) |
| V10 | the compiler itself written in Varde (full self-hosting) | implemented on branch `v10` (V10 done, tag `v10` pushed to origin; report in docs/reports/v10.md) |
| V11 | a mature language: correct number parsing and printing, `==` on tuples and arrays, Unicode case, general dictionary keys, generic protocols, task cancellation, language version marker, `comptime` run by the compiler | done on branch `v10` (report in docs/reports/v11.md) |
| V12 | developer tools: language server (symbols, references, formatting, signature help, semantic tokens, comptime errors), debug info, profiler, debugger, debug adapter, VS Code extension, `check`/`fmt` on folders | done on branch `v10` (report in docs/reports/v12.md; the VS Code extension has not been run in VS Code) |
| V13 | package manager: `varde.pkg`, dependencies with semantic versions, a directory register with SHA-256 checksums, the lock file `varde.pakker.lock`, `install`/`update`/`add`/`tree`/`publish` | implemented on branch `v10`; second grading round fixed, final grading pending (report in docs/reports/v13.md; the register is a folder, there is no network register) |
| V14–V15 | advanced features and Varde IDE 1.0, production readiness | planned, see [docs/ROADMAP.md](docs/ROADMAP.md) |

V10 detail, from [docs/milestones/v10.md](docs/milestones/v10.md): the
compiler is written in Varde (`compiler/*.varde`, 52 files, about 38 000 lines):
lexer (V10.2), parser and AST (V10.3), type checker (V10.4), IR, optimiser and
WebAssembly encoder for the core language (V10.5), and the rest of the
language: async, apps, services, the message format and the `kompilator`
unit (V10.6). For every source it gives the same WebAssembly module as the Rust
compiler, byte for byte, or the same diagnostic (checked against a corpus of
several hundred sources, differential fuzzing and the compiler's own source).
The bootstrap works (V10.7): `just bootstrap` (or `varde bootstrap`) builds the
compiler unit with the Rust compiler (stage1), then stage1 builds it again while
running on Varde's own engine (stage2), and stage2 builds it once more
(stage3). All three are the same 1 081 040 bytes, and stage3 compiles the test
corpus like Rust does. `varde build` itself is still the Rust compiler; the
Varde compiler is a `kompilator` unit that runs on `varde-wasm`. One
compilation of the compiler's own source takes about 7 minutes on that engine
(speed is not a goal of V10, see D102). ARM64 is checked under qemu
(`just arm64-qemu`) and on GitHub (`arm64-native.yml`), D154; see
`docs/STATE.md`. Known gaps are listed in `docs/STUBS.md`.

Work on `v10` has also included x86-64 AOT work: a register-argument calling
convention behind an unchanged external stack entry (D82), an ABI audit (D83),
stack alignment at external calls (D84) and a native x86-64 test harness (D85).
All decisions are in [docs/decisions.md](docs/decisions.md).

## 3. Architecture

```
 .varde source
      │
      ▼
 varde-syntax   lexer, parser (with error recovery), AST, formatter, diagnostics
      │
      ▼
 varde-types    name resolution, inference, generics, Optional/Result, exhaustive
      │         match, capability checks, blocking-call checks
      ▼
 varde-ir       lowering to a WASM-shaped IR; constant folding, inlining, dead code
      │
      ▼
 varde-wasmgen  IR → WebAssembly binary          ──►  .wasm ──► varde-cli pkg ──► .tindrapp
      │
      ├──────────────► varde-wasm   decoder, validator, interpreter (own engine)
      └──────────────► varde-aot    WASM → x86-64 and ARM64 machine code
                                     (runtime support: varde-rt; test host: varde-host-mock)
```

| Component | Crate | Notes |
|---|---|---|
| Lexer, parser, AST, formatter | `varde-syntax` | Recursive-descent parser with error recovery; `varde fmt` is idempotent and fuzzed. |
| Type system | `varde-types` | Includes capability checks and the "no blocking in UI code" check. |
| Intermediate representation | `varde-ir` | WASM-shaped IR and the runtime helpers the generated code uses (reference counting, UTF-8 strings). |
| WebAssembly backend | `varde-wasmgen` | Encodes the IR as a WebAssembly module. |
| Own WebAssembly engine | `varde-wasm` | `no_std` + `alloc`. Checked against a corpus of official WebAssembly spec tests (`tests/spec/`, 38 files); skipped cases are listed in [docs/STUBS.md](docs/STUBS.md). |
| AOT backend | `varde-aot` | `no_std` + `alloc`. Has an x86-64 and an ARM64 code generator, a shared register allocator, and a prologue/frame optimiser. See [docs/developing-en.md](docs/developing-en.md). |
| Runtime layout | `varde-rt` | `no_std`. The constants and memory layout that Tindr relies on. |
| Host contract and mock | `api/*.vapi`, `docs/tindr-api.md`, `varde-host-mock` | The host functions an app may call. The mock host draws UI as a text tree and keeps files in a temporary directory; all tests use it. |
| Driver | `varde-cli` | The `varde` command: `build` (`--debug`), `run`, `check`, `fmt`, `pkg`, `lsp`, `dap`, `debug`, `profile`. Also the language server, packages (`.tindrapp`) and the hot-reload protocol. |
| Self-hosting (V9) | `varde-selfhost` | The Rust compiler built for `wasm32-wasip1` and run on Varde's own engine (`just selfhost`). |
| Self-hosting (V10) | `compiler/*.varde`, `selfhost/unit.varde` | The compiler written in Varde: lexer, parser, type checker, lowering, optimiser and WebAssembly encoder, plus the `VardeKompilator` unit. Module-for-module equal to the Rust compiler; builds itself in `just bootstrap` (stage1 = stage2 = stage3). |

`varde-rt`, `varde-wasm` and `varde-aot` are `no_std` + `alloc` because they are
meant to be embedded in Tindr. `just nostd` builds them for
`x86_64-unknown-none` and `aarch64-unknown-none`.

Note on self-hosting: in V9 "self-hosting" means the Rust-written compiler,
compiled to WebAssembly, compiles programs while running on Varde's own engine.
It does **not** mean the compiler is written in Varde. That is V10: the Varde
compiler in `compiler/` builds itself (`just bootstrap`), but `varde build`
still runs the Rust compiler.

## 4. Platforms, backends and what is verified

The backends are **not** verified equally. This table says what kind of
evidence exists for each. Details: [docs/reports/x86-native.md](docs/reports/x86-native.md).

| Backend / platform | Executes real machine code? | Evidence |
|---|---|---|
| WebAssembly output (`varde build`) | not applicable | Runs on Varde's own interpreter (`varde-wasm`) in all `varde run`/example tests. |
| ARM64 AOT | **Yes, natively** on Apple Silicon (JIT tests, spec corpus, benchmarks) | Timed on Apple Silicon (the x86-64 backend has been timed natively on a GitHub-hosted runner, see `docs/reports/perf-baseline.md`). Recorded benchmark ratios against equivalent Rust are about 1.26x (hash), 1.30x (memory) and 1.33x (recursion), against a 2x goal ([docs/reports/aot-slow-path.md](docs/reports/aot-slow-path.md)). These are results from one machine and not a general performance claim. |
| x86-64 AOT, emulator | No: our own x86-64 emulator in test code (`crates/varde-aot/tests/support/emu.rs`) | Covers the spec corpus, fuzzing and the ABI tests. The emulator was written by the project itself, so it proves the code against the project's reading of the manual, not against a CPU. |
| x86-64 AOT, static decoding | No | LLVM (`llvm-objdump`) decodes all generated code: all bytes are valid instructions and every external call site has the required stack-alignment sequence. Proves validity, not behaviour. |
| x86-64 AOT, native execution | **Yes**, on x86-64 Linux only | 9 native tests (`crates/varde-aot/tests/native_x86.rs`) passed on a GitHub-hosted `ubuntu-24.04` runner at commit `5a00e6d`. Narrow by design: nine programs and models, one OS. Not run natively on macOS Intel or Windows. The x86-64 backend is timed natively on x86-64 Linux (`just perf`, `docs/reports/perf-baseline.md`). |

Other things to know:

- The native x86-64 harness uses the System V ABI, so it needs an **x86-64
  Unix** host (Linux, or macOS Intel). Windows through WSL2 Ubuntu works because
  it is real Linux; native Windows (PowerShell) is not supported.
- Tindr's own entry code for AOT output has not been seen by this project; the
  external entry ABI is documented in [docs/FOR-TINDR.md](docs/FOR-TINDR.md).
- On Apple Silicon (ARM64) the 9 native x86-64 tests are reported as
  **ignored**. An ignored test is not a passed test and proves nothing.

## 5. Repository structure

| Path | What is there |
|---|---|
| `crates/varde-syntax` | lexer, parser, AST, formatter, diagnostics |
| `crates/varde-types` | semantic checks |
| `crates/varde-ir` | IR, optimisations |
| `crates/varde-wasmgen` | WebAssembly encoder |
| `crates/varde-wasm` | own WebAssembly engine |
| `crates/varde-aot` | AOT backends (`src/x86_64.rs`, `src/aarch64.rs`, register allocator); its `tests/` hold the emulator, the native harness and the benchmarks |
| `crates/varde-rt` | runtime layout shared with Tindr |
| `crates/varde-host-mock` | fake Tindr host for tests |
| `crates/varde-cli` | the `varde` binary, LSP, packaging; most end-to-end tests |
| `crates/varde-selfhost` | compiler packaged as a WASI module |
| `compiler/` | the V10 compiler written in Varde (52 files; the bootstrap is `just bootstrap`) |
| `std/` | the standard library, written in Varde |
| `api/` | `.vapi` host contract files |
| `examples/` | runnable programs, each with a hand-written `.expected` where it prints output |
| `tests/` | parse, check and run cases, and the WebAssembly spec corpus (`tests/spec/`) |
| `templates/app/` | app template |
| `docs/spec.md` | the language specification (grammar, types, memory, capabilities, async) |
| `docs/guide-en.md`, `docs/guide-no.md` | language guide |
| `docs/developing-en.md`, `docs/developing-no.md` | compiler and ABI internals |
| `docs/decisions.md` | architecture decisions (D1 and up) |
| `docs/milestones/` | goal and acceptance tests per milestone |
| `docs/reports/` | report per milestone and audit |
| `docs/STATE.md`, `docs/journal.md` | current state and work log |
| `docs/STUBS.md` | temporary stubs and known skips |
| `docs/FOR-TINDR.md`, `docs/tindr-api.md` | what the Tindr side must do; host API |
| `justfile`, `rust-toolchain.toml` | commands and the pinned toolchain |
| `.github/workflows/x86-native.yml` | CI on a genuine x86-64 Linux runner |

Most of the project's own documentation is in Norwegian; code, comments and
commit messages are in English.

## 6. Requirements

Taken from `rust-toolchain.toml`, the `justfile` and `.github/workflows/x86-native.yml`:

| Need | Version / detail | Used for |
|---|---|---|
| Rust via **rustup** | toolchain **1.99.1** (pinned), components `rustfmt` and `clippy`, targets `x86_64-unknown-none`, `aarch64-unknown-none`, `wasm32-wasip1` | everything |
| Cargo | comes with the toolchain | everything |
| **just** | any recent version (the CI uses the `extractions/setup-just@v2` action) | the commands in `justfile` |
| **perl** | present by default on macOS and Linux | the `justfile` wraps test runs in a `perl` alarm timeout |
| **clang** and **llvm-objdump** | any recent LLVM | only `just x86-static` (and therefore `just ci`) |
| x86-64 Unix CPU | Linux or macOS Intel | only the native tests; elsewhere they are ignored |

Platform notes:

- `llvm-objdump` must be found by that name (the test falls back to
  `objdump`, but the checks are written for LLVM's output). On macOS, Xcode's
  command line tools provide it; `just x86-static` finds it through
  `xcrun --find llvm-objdump`. On Ubuntu, `apt install clang llvm` puts it in
  `/usr/lib/llvm-*/bin`, which is not always on `PATH`.
- No other tools are needed. There are no third-party Cargo dependencies.

## 7. Installation and setup

The same commands for every platform: install rustup, the toolchain and `just`,
then clone.

Install the toolchain (all platforms; run once):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
rustup toolchain install 1.99.1 --profile minimal -c rustfmt,clippy \
  -t x86_64-unknown-none,aarch64-unknown-none,wasm32-wasip1
cargo install just
```

(`cargo install just` can be replaced by `brew install just` on macOS or your
package manager. Inside the repository `rust-toolchain.toml` selects 1.99.1.)

| Platform | Extra steps |
|---|---|
| **macOS, Apple Silicon (ARM64)** | `xcode-select --install` for clang and `llvm-objdump`. The native x86-64 tests are ignored here. |
| **macOS, Intel** | `xcode-select --install`. The native tests should run (the harness has a macOS branch for `mmap`), but this combination has **not been verified**; Linux x86-64 is the verified one. |
| **Linux x86-64** (verified in CI on Ubuntu 24.04) | `sudo apt-get install -y clang llvm build-essential perl curl git`, then put LLVM on `PATH`: `export PATH="$(ls -d /usr/lib/llvm-*/bin \| sort -V \| tail -n 1):$PATH"` |
| **Windows** | Use **WSL2 with Ubuntu**, then follow the Linux column *inside* WSL. Clone into the Linux filesystem (`~/varde`), not `/mnt/c`. Native PowerShell/cmd is not supported: the native test trampoline uses the System V ABI. |

## 8. Build and run

```bash
git clone https://github.com/olivermolandeyde-ux/varde.git
cd varde
git checkout refs/heads/v10   # V10 and V11 are done; the tag v10 is the self-hosting release
cargo build --release -p varde-cli
./target/release/varde run examples/02_hei.varde      # prints: Hei, verden!
```

Other commands (the usage text in `crates/varde-cli/src/main.rs` is the
reference):

```bash
./target/release/varde check examples/02_hei.varde
./target/release/varde build examples/02_hei.varde -o hei.wasm
./target/release/varde fmt --check examples/02_hei.varde
./target/release/varde --lang no check examples/02_hei.varde     # Norwegian messages
./target/release/varde pkg examples/01_teller.varde -o teller.tindrapp
```

Without a release build you can use `cargo run -q -p varde-cli -- run examples/02_hei.varde`.

Notes:

- `varde run` runs programs with a `main` function. App and service files such as
  `examples/01_teller.varde` have no `main`; `varde run` says so
  (`no 'main' export`). They are built with `varde pkg` and exercised by the
  tests against the mock host.
- `varde lsp` starts the language server on stdin/stdout; `varde dap` starts the
  debug adapter. `editors/vscode/` is a VS Code extension that starts both. Its
  keyword list is tested against the lexer, but the extension itself has not been
  run in VS Code here (no VS Code in the build environment).
- `varde check` and `varde fmt` take folders; `varde check --json` prints diagnostics
  as a JSON array. `varde debug` and `varde profile` are listed in the guide; their commands are `break`, `run`, `continue`, `step`, `next`, `finish`, `bt`, `locals`, `quit` and `--top N`.
- The repository is private at the time of writing, so cloning may require
  access.

Verified on macOS ARM64 (Apple M5): the build, `run`, `check`, `build`,
`fmt --check` and `pkg` commands above. They have **not** been run on Linux
x86-64 or Windows/WSL2 by hand (the compiler build and tests do run there in
CI).

## 9. Testing guide

### Four different kinds of evidence

1. **Emulator tests.** x86-64 code is executed by a software emulator in the
   test code. Runs on any machine. Proves behaviour against the project's own
   model of x86-64, not against a CPU.
2. **Static x86-64 decoding.** LLVM decodes the generated bytes. Needs `clang`
   and `llvm-objdump`. Runs on any machine. Proves the encoding is valid and
   that call sites have the right instruction sequence; does not execute
   anything.
3. **Native x86-64 execution.** The generated code runs on the CPU through a
   hand-written trampoline. Only meaningful on an **x86-64 Unix** host. On any
   other host the tests are reported as `ignored`. **An ignored test is not a
   passed test**; if the output says `9 ignored`, nothing ran natively.
4. **Performance benchmarks.** Time AOT code against equivalent Rust. ARM64 is timed
   by the AOT benchmarks (`just bench`); x86-64 by `just perf` (native x86-64 Linux; the `just bench` x86-64 part skips itself). Run in
   release mode.

### Command reference

| Command | What it does | Architecture | Success looks like |
|---|---|---|---|
| `just check` | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `varde fmt --check` on `examples/` and `tests/run/`, then `cargo test --workspace -q` (fast tests; emulator tests included; 300 s timeout) | any | exit code 0, every `test result:` line says `ok` |
| `just nostd` | builds `varde-rt`, `varde-wasm`, `varde-aot` for `x86_64-unknown-none` and `aarch64-unknown-none` | any | exit code 0 |
| `just test` | `check` + `nostd` | any | exit code 0 |
| `just fuzz` | fuzz smoke test of the parsers and the WASM decoder (`VARDE_FUZZ_ITERS`, default 300 000), release mode | any | exit code 0 |
| `just slow` | the `host_examples` tests in release mode (ignored by default because they are slow) | any | exit code 0 |
| `just selfhost` | builds `varde-selfhost` for `wasm32-wasip1` and runs the compiler on Varde's own engine | any | exit code 0 |
| `just bench` | compile-speed benchmark (100 000 lines under 5 s), and the AOT benchmarks | compile-speed on any host; AOT-vs-Rust timing only on ARM64: **on x86-64 that part returns early, times nothing and still counts as passed** | exit code 0. On ARM64 a table of ratios |
| `just x86-static` | LLVM decodes all generated x86-64 code (static; not execution) | any, needs `clang` and `llvm-objdump` | exit code 0; test output reports functions and instructions decoded and no invalid instruction |
| `just x86-native` | the 9 native x86-64 tests; first prints a warning on non-x86 hosts | **x86-64 Unix only** | `9 passed; 0 failed; 0 ignored`. On ARM64: `IGNORED; nothing ran natively` and `9 ignored` — not a pass |
| `just parser-slow`, `just types-slow`, `just ir-slow`, `just backend-slow` | the large differential tests of the Varde compiler against the Rust compiler (V10.2–V10.6): parser, type checker, IR and encoder, and the backend with fuzzing and the compiler compiling itself. Each is `#[ignore]`d in `just check`. | any (4 cores, about 8 GB of memory per test; run one at a time) | exit code 0 |
| `just bootstrap` | V10.7: stage1 (built by Rust) builds stage2 on `varde-wasm`, stage2 builds stage3; `stage1 == stage2 == stage3`; then stage3 compiles the corpus like Rust. About 18 minutes. | any | exit code 0 and `1 passed` |
| `just ci` | `test` + `fuzz` + `bench` + `slow` + `parser-slow` + `types-slow` + `ir-slow` + `backend-slow` + `bootstrap` + `selfhost` + `x86-static`. About 3 to 4 hours on 4 cores with `VARDE_TIME_SCALE=4` (D134; the time limits are scaled; the development machine is faster). | any (see `bench`) | exit code 0 |
| `cargo test --release -p varde-aot` | all AOT tests in release mode (release can expose bugs that debug hides). The ignored tests (native harness on non-x86, decoding, benchmarks) are listed as `ignored` | any | all `test result:` lines `ok`. On ARM64 expect 13 ignored (8 native, 3 decoding, 2 benchmarks) |
| `cargo test -p varde-aot --test native_x86 -- --nocapture` | the 9 native tests directly, printing the environment for each | **x86-64 Unix only** | each test prints `arch=x86_64 os=linux native` (or `macos`), then `test result: ok. 9 passed; 0 failed; 0 ignored` |

### Package manager (V13)

A folder with a `varde.pkg` is a package (`navn`, `versjon`, and `[avhengigheter]` with a version requirement such as `"^1.2"` or a path `{ sti = "../lib" }`). The register is a folder (`--register DIR` or `VARDE_REGISTER`), one subfolder per name and version, each with a `SHA256` file.

| Command | What it does |
|---|---|
| `varde install [dir]` | resolves the dependencies (highest allowed version, one major version per package), writes `varde.pakker.lock` |
| `varde update [names]` | like `install`, but may move the named packages (all if none) to newer versions |
| `varde add NAME [REQ \| --path DIR]` | adds a dependency to `varde.pkg` and installs; the manifest is kept if that fails |
| `varde tree [dir]` | shows the resolved tree; read-only, never writes the lock file |
| `varde publish [dir] --register DIR` | copies the package into the register with its checksum; a version is never overwritten |
| `varde build` / `run` on a folder with `varde.pkg` | builds with the dependencies; `--locked` fails if the lock file is out of date |

`tindr` and `varde` cannot be package names. Messages come in English and Norwegian (`--lang no`). Limits are listed in [docs/STUBS.md](docs/STUBS.md).

Recorded results for these commands, per commit, are in
[docs/reports/x86-native.md](docs/reports/x86-native.md) and
[docs/STATE.md](docs/STATE.md).

## 10. Testing on an Intel PC

This section is for someone with an x86-64 computer who wants to check that the
native tests pass. It is short on purpose.

**An Intel CPU alone is not enough.** The machine must run a 64-bit Linux (or
Intel macOS) directly. These do **not** count as native x86-64 and are not
supported: native Windows PowerShell, a 32-bit OS, an ARM Linux virtual machine
or any x86 emulation layer (qemu, Rosetta on Apple Silicon). The harness labels a
translated run (Rosetta) as not native.

### Step 1: get the code

```bash
git clone https://github.com/olivermolandeyde-ux/varde.git
cd varde
git checkout v10
git rev-parse HEAD        # note this for a report
```

### Step 2: install prerequisites

- **Linux (Ubuntu/Debian):** follow [section 7](#7-installation-and-setup), the
  Linux row.
- **Windows:** install WSL2 with Ubuntu (`wsl --install -d Ubuntu` in an
  administrator PowerShell), open the Ubuntu terminal, then follow the Linux
  row there, and do everything in the Ubuntu terminal.
- **Intel Mac:** follow the macOS Intel row. Not verified.

### Step 3: verify the machine

```bash
uname -m                      # must print: x86_64
uname -s                      # Linux (or Darwin on an Intel Mac)
rustc -vV | grep host         # Linux: host: x86_64-unknown-linux-gnu
                              # Intel Mac: host: x86_64-apple-darwin
rustc -vV | grep release      # release: 1.99.1
```

If `uname -m` prints `aarch64` or `arm64`, stop: this is not an x86-64 machine.

### Step 4: run the nine native tests

```bash
cargo test -p varde-aot --test native_x86 -- --nocapture
```

Success: the output contains nine lines like `arch=x86_64 os=linux native`,
and the last line is

```
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

(`just x86-native` does the same.) The harness has exactly nine tests:
`the_native_trampoline_enters_and_leaves_cleanly`,
`native_external_calls_are_aligned_for_every_signature`,
`native_r10_and_every_live_value_survive_external_calls`,
`native_nested_frames_preserve_each_others_registers`,
`native_internal_calls_with_stack_arguments`,
`native_indirect_calls_through_the_thunk`,
`native_recursion_with_an_external_call_per_level` and
`native_traps_and_the_stack_limit_work_through_the_thunk` and
`native_memory_copy_and_fill_follow_memmove_and_fill`.
Anything with `ignored` in it means the host was not recognised as x86-64 Unix.

### Step 5: run the full regression suite

```bash
cargo test --release -p varde-aot
just ci
```

`just ci` takes several hours (see the table above; `VARDE_TIME_SCALE=4 just ci`). It needs
`clang` and `llvm-objdump` on `PATH`. If you only want the quick check, run
`just check`.

### Step 6: report a problem

Open an issue (or send the maintainer a message) with:

1. the commit (`git rev-parse HEAD`);
2. the output of `uname -a`, `rustc -vV` and `grep -m1 'model name' /proc/cpuinfo`
   (Linux);
3. the exact command you ran and its **complete** output, not a summary;
4. whether you ran it in WSL2, a virtual machine or on bare metal.

A failing native test is a useful result: the harness was written to fail
loudly, and a failure on a real CPU is exactly what it is for.

## 11. Contributing

1. Clone and build as in [section 8](#8-build-and-run).
2. Read [AGENTS.md](AGENTS.md) (project rules), [docs/STATE.md](docs/STATE.md)
   (what is current) and the relevant entries in
   [docs/decisions.md](docs/decisions.md).
3. Work in small steps on a branch. Before submitting, run `just check`; for
   changes to the backends or runtime also `cargo test --release -p varde-aot`
   and `just ci`.
4. Do not weaken, skip or delete a test to get green, and do not hard-code
   expected output. Temporary stubs are recorded in `docs/STUBS.md`.
5. **Architecture decisions** are numbered (`D1`…) in `docs/decisions.md`. To
   change one, add a new decision that says what it replaces and why; do not
   silently rewrite history.
6. **ABI compatibility.** The AOT external entry convention (arguments on the
   stack, results in registers) and the host contract in `api/*.vapi` and
   `docs/tindr-api.md` are what Tindr depends on. Changes need a new version
   number and an entry in `docs/FOR-TINDR.md` saying what the OS side must do.
   Decisions D82–D85 describe the current x86-64 convention, alignment rules
   and native harness.
7. Code, comments and commits in English; reports and `STATE.md` in Norwegian
   (bokmål). Every file starts with an SPDX line.
8. Report bugs with the information in section 10, step 6, plus a minimal
   `.varde` program or a failing test if you can.

## 12. License

Varde is proprietary software under VTL 1.0, one license for Varde and Tindr OS;
the full text is in [LICENSE](LICENSE). Source files carry
`SPDX-License-Identifier: LicenseRef-VTL-1.0`.

- Releases published before the change (the tags `v0` to `v9`) were released under
  Apache License 2.0 and stay under it (VTL section 26.2).
- The WebAssembly spec test files in `tests/spec/` are third-party data under
  Apache-2.0 (see [docs/third-party.md](docs/third-party.md)).
- The app template in `templates/app/` stays under Apache-2.0, so an app started
  from it carries no restrictions from the template (D100 in
  [docs/decisions.md](docs/decisions.md)).

---

## Norsk sammendrag

Varde er programmeringsspråket til operativsystemet Tindr: ett språk for apper
(UI) og tjenester (backend), kompilert til WebAssembly. Kompilatoren er skrevet
i Rust, og prosjektet har sin egen WASM-motor og sin egen AOT-kompilator til
x86-64 og ARM64. Varde 1.0 er `v9`; kompilatoren skrevet i
Varde selv (V10) er ferdig og tagget `v10`, og V11 (et modent språk) er ferdig på grenen `v10`. Hele planen fra V10 til V15 står i `docs/ROADMAP.md`, og IDE-planen i `docs/IDE-ROADMAP.md`. Nativ x86-64-kjøring
er verifisert på Linux (9 av 9 tester, GitHub Actions); både ARM64 og x86-64 er tidtatt mot Rust (`docs/reports/perf-baseline.md`). Se `docs/STATE.md` og `docs/guide-no.md`.
