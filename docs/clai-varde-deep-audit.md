# Varde — Deep Audit (pre-V10.3): storage cleanup, verification of Clai's report, ranked findings

**Branch / HEAD:** `v10` @ `d9f73a9` ("Complete V10.2 …"). **Audit date:** 2026-11-21.
**Repo path now:** `~/Documents/Prosjekter/varde` (STATE.md and Clai's report still say `~/Developer/varde`).
**Scope rule:** no source, test or architecture document was changed. The only file written is this one. Clai's original report is preserved verbatim in Appendix A.

## Progress log (resume here if interrupted)

| Part | Status |
|---|---|
| 0. Storage investigation + cleanup | DONE (nothing deleted; see §0) |
| 1. Where Clai stopped | DONE (§1) |
| 2. Verification of Clai's claims against source | DONE (§2) — reading only; nothing could be executed (§Limitations) |
| 3. Ranked findings P0–P3 | DONE (§3) |
| 5. Round 2 (2026-11-21): nested copy, uncommitted diff, ABI discrepancy, test duration, parser error recovery, decisions | DONE (see "Addendum — Round 2"; it **supersedes** earlier text where they disagree: P0-1/P2-1/P2-5 are corrected there) |
| 6. Round 3 (2026-11-21): decision `Kompileringsresultat`, re-verified defects, integration design, placement, migration plan | DONE as a **plan only** (see "Addendum — Round 3"); implementation awaits approval |
| 4. Not yet done | Re-running the test suite and timings once a Rust toolchain + git exist on this machine; deeper read of `lower.rs`/`expr.rs` correctness (7 000 + 2 500 lines were sampled, not read end to end) |

## Limitations (read first)

- **No Rust toolchain and no working `git` on this machine.** `~/.cargo` does not exist; `/usr/bin/git` is the Xcode stub ("No developer tools were found"). So `cargo test`, `just check`, `git status`, `git diff` and `git log` could not be run. Every statement below is from reading files, raw `.git` metadata (`HEAD`, `logs/HEAD`, `refs/`) and file mtimes. Test counts and timings quoted from elsewhere are **repeated, not re-measured**.
- **Round 2 update:** git is still unusable, but a read-only reader for git objects (loose and packed) was written in the session scratchpad (not in the repo) and used to read HEAD's tree and blobs and to hash working files, so HEAD-vs-working-tree comparison is now **verified**, not inferred. Tests and timings still cannot be executed.
- Per `docs/STATE.md`, installing software needs Oliver's explicit yes, so nothing was installed.

---

## 0. Storage investigation and cleanup

**Result: there is no multi-gigabyte visualization problem in this checkout. 0 bytes were recovered, nothing was deleted.**

### Measured (`du`)

| Path | Size | What it is |
|---|---|---|
| `.` (whole repo) | **21 MB** | |
| `varde/` (nested) | 10.4 MB | byte-identical duplicate of the project, see below |
| `tests/` | 3.8 MB | corpora (`spec` 1.5 MB, `check` 1.3 MB, `parse` 0.7 MB, `run` 0.4 MB) |
| `.git` | 3.4 MB | |
| `crates/` | 2.3 MB | 10 crates, 41 451 lines of Rust |
| `docs/` | 0.7 MB | |
| everything else | < 0.2 MB | |

### Visualization search

Searched the tree (excluding `.git`) for: `*visual*`, `*viz*`, `*graphviz*`, `*.dot`, `*.svg`, `node_modules`, `target`, `__pycache__`, `.cache`, and text mentions of visualization / graphviz / mermaid. **Zero file hits.** The one text hit is `crates/varde-cli/src/lsp.rs` (a language-server source file, not a visualization tool). There is no `target/` (nothing was built here), no `node_modules`, no generated images. `Cargo.toml` has no visualization dependency and `Cargo.lock` is 1 KB (workspace-internal crates only).

The only tool-owned directories are `.freebuff/` (37-byte `project-id`) and `.impeccable/` (27-byte `hook.cache.json`); both are trivial and are other agents' bookkeeping.

### The one real redundancy

`varde/` inside the repo is a **complete second copy** of the project including its own `.git`:

- `diff -rq . varde` (excluding `.git`, `.DS_Store`, `varde`) → **no differences**.
- `diff -rq .git varde/.git` → **no differences**; both have `v10` at `d9f73a9`.
- It is **not in the outer repo's index** (no `varde/crates/…` entries) and not in `.gitignore`, so git would list it as untracked.
- Cost: **10.4 MB** (≈ 50 % of the checkout). Created 2026-11-18 09:25 (looks like an accidental copy into itself).

**Decision: left in place.** It is provably redundant, but (a) the gain is 10 MB, (b) I cannot run `git` here to double-check the outer repo state, and (c) you asked for nothing to be deleted without clear safety and this is not what you described. If you want it gone: `rm -rf varde/` from the repo root is safe given the evidence above. It also confuses globbing tools (`grep -r`, `find`) and doubles every search hit, so removing it is worthwhile.

### Outside the repo (looked at, not touched)

`~/Library/Caches` is 893 MB, dominated by `com.anthropic.claudefordesktop.ShipIt` (656 MB, the desktop app's updater). Not Varde-related; not touched.

### Conclusion on the "several gigabytes" premise

The several-GB usage came from the previous computer and is **not reproduced here**. On that machine it was most likely a Rust `target/` directory (which is `.gitignore`d, and a workspace with AOT + WASM + `wasm32-wasip1` + two bare-metal targets builds to GBs) rather than a visualization tool; I cannot confirm that from this machine. Practical guidance when the toolchain is installed: `cargo clean` is the safe, regenerable way to recover that space (the project pins Rust 1.99.1 with targets `x86_64-unknown-none`, `aarch64-unknown-none`, `wasm32-wasip1` in `rust-toolchain.toml`).

### Missing tools (not restored)

`cargo`/`rustc`/`rustup`, `just` and a real `git` are absent. These are build prerequisites, not visualization tools, and installing them needs your yes. Needed to run anything: install Xcode Command Line Tools (`xcode-select --install`) and `rustup` (it will fetch the version pinned in `rust-toolchain.toml`), plus `just`.

---

## 1. Where Clai stopped

The only Clai artifact in the repository is `docs/clai-varde-deep-audit.md` (17 100 bytes, written 2026-11-18 14:17, untracked). **It is not a partial report that stops at P0-A.** It is a finished-looking report covering P0-A, P0-B, P0-C, the test-driver gate and the technical-debt table, ending in "V10.3 is ready to proceed". The rate-limit interruption therefore happened *after* that file was written, or the file was written as a wrap-up; there is no other note or partial report to resume from (searched `docs/`, repo root, `.git`; the 40-byte `.git/kilo` file holds a bare SHA and is unrelated).

What Clai did leave, verifiable by mtime (both **after** the last commit at 2026-11-18 10:49):

- `crates/varde-ir/src/lower_compiler.rs` — modified 14:05 (293 lines; `Result<[UInt8], String>` support, retain on error path, release of previous buffers).
- `crates/varde-cli/tests/compiler_unit.rs` — modified 14:24 (adds the leak test and the 253-call timing test).

These are **uncommitted** changes (inferred from mtimes; `git status` not runnable). `docs/STATE.md` (10:47) and `docs/STUBS.md` still describe the *old* ABI ("rejects `Result`, always returns 0"), so documentation and code disagree.

The "pre-V10.3 architectural audit" that Clai verified is not in the repo, so the claims Clai quotes from it (e.g. "under 2 seconds") cannot be checked at their source.

---

## 2. Verification of Clai's claims against source

| # | Clai's claim | Verdict | Evidence |
|---|---|---|---|
| 1 | Result layout: tag at `HEADER`, payload pointer at `HEADER+SLOT` (offset 24) must be *loaded*, not offset-arithmetic'd | **CONFIRMED** | `case_offset(j) = HEADER + SLOT*(j+1)`, "slot 0 holds the case" (`crates/varde-ir/src/lower.rs:637-640`); constants `HEADER=16`, `SLOT=8` (`crates/varde-rt/src/lib.rs:36-54`); the patched loads at `lower_compiler.rs:184,196,210`. `Result` is declared `ok` then `err` (`std/prelude.varde:115-118`), so tag 0 = ok is right. |
| 2 | RC trace is sound (bytes_pack borrows; retain error string before releasing the enum) | **CONFIRMED by reading** | `bytes_pack` doc: "The array is borrowed; the result is owned" (`rt.rs:1017-1018`); retain at `lower_compiler.rs:213` precedes release at `:217`. Static strings are `IMMORTAL` (`rt.rs:87-98`), so the `release` of a previous static error at the next call is a no-op: no bug. **Not executed** here. |
| 3 | Unpatched code leaked 1 block per call; patch fixes it | **PLAUSIBLE, not re-run** | The release-previous-globals prologue exists (`lower_compiler.rs:114-130`); the test asserts constant `varde_live` (`compiler_unit.rs:201-269`). |
| 4 | Arena truncation to a watermark cannot dangle IDs | **CORRECT but beside the point** | The proof is fine for an append-only arena. But the Rust parser has **no arena**: it builds `Box` trees (`ast.rs`, `Expr { kind, span }`), so "rollback" is a *design rule for the future Varde parser*, not something to verify in current code. |
| 5 | Rust parser skips a failed statement; `Stmt` has no error variant; only `ExprKind::Error` | **CONFIRMED, citations wrong** | `skip_statement` at `parser.rs:312`, used at `:919` (members) and `:1187` (statements); `enum Stmt` (`ast.rs:214`) has no error variant; `ExprKind::Error` at `ast.rs:272`, produced at `parser.rs:1663`. Clai cited `parser.rs:1040-1060` and `:430` — **neither is right** (`binary` is at `:1385`). Do not rely on Clai's line numbers. |
| 6 | Architecture doc requires a synthetic error statement | **PARTLY** | Doc §4.3/§5.3 (`docs/analysis/v10-compiler-architecture.md`) says "an `Error` node where a construct is missing", but §5.3 *tests* compare only the **first error + position** on the 75 err-cases, and the AST dump only on ok-cases. So statement-count parity on *error* inputs is not actually gated. Clai's "failure" scenario is real only if the dump is compared on error files. Decide this explicitly (P1-3). |
| 7 | Expression NodeIds are post-order, deterministic | **TRUE and sufficient**, but irrelevant to Rust: Rust has no NodeIds. Determinism hazards that *do* matter are listed in P1-4. |
| 8 | "253 cases in under 2 s" is false; real ≈ 107 s | **CORROBORATED, not independent** | `docs/STATE.md` reports 106.47 s for 257 files and 54.38 s for the 6 V10.2 tests; same order as Clai's 107.61 s. Root cause Clai did not state: see P1-1. |
| 9 | `varde-wasmgen/src/lib.rs:257` `0x24` is the `global.set` opcode, not a layout constant | **CONFIRMED** | `crates/varde-wasmgen/src/lib.rs:257` inside `Instr::GlobalSet`; `0x23` is `GlobalGet` just above. Raw opcode literals are normal for this file. |
| 10 | Missing `Camera`/`VideoStream`/`gate_attach`/`gate_reply_read` lowering is a **silent miscompile** | **REFUTED** | Unhandled builtins end in `self.not_yet(...)` (`lower.rs:6958-6965`), which records a `NOT_YET` **compile error** (`lower.rs:688-700`). It is a loud failure, not a miscompile. Camera is documented in `docs/STUBS.md:22`. **Undocumented:** `gate_attach`/`gate_reply_read` (`api/gate.vapi:13,18`) have zero uses in `crates/` although `docs/decisions.md:117` makes `gate_attach` part of the wire protocol; and `HOST` in `lower_ui.rs:21-51` lacks them, so `Lowerer::host` (`lower_ui.rs:135-150`) would **panic** (`unwrap_or_else(|| panic!(...))`) if anything ever asked for one. |
| 11 | `lower.rs:596` says "ponytail: insertion sort, O(n²)" | **CITATION WRONG** | No such comment: line 596 is an expression walker. Real `ponytail` notes: `lower.rs:3266` (dictionary linear search), `rt.rs:673`, `rt.rs:1506`. The *claim* (O(n²) sort, O(n) dictionary) is true and recorded in `docs/STUBS.md:13`. |
| 12 | Cross-package imports not type-checked | **CONFIRMED** | `NOT_YET` in `crates/varde-cli/tests/examples.rs:110-114`, `docs/STUBS.md:20`. |
| 13 | `comptime` is a purity check only | **CONFIRMED** | `comptime_pure` at `crates/varde-types/src/expr.rs:1058`; `docs/STUBS.md` rows on `comptime`. |
| 14 | Host ABI "duplicated across 6 layers" | **CONFIRMED (≥4 layers), mitigated** | `varde-rt` constants, `HOST` table (`lower_ui.rs:21`), `api/*.vapi`, `std/tindr.varde`, host-mock `host.rs`. The `HOST` comment says a test keeps it in step with the `.vapi` files, but `gate_attach`, `gate_reply_read`, `camera_open` are in `.vapi` and **not** in `HOST`, so either the test is partial or is intentionally lenient (see P2-3). |
| 15 | "All 7 `compiler_unit` tests pass with 0 warnings" | **UNVERIFIED** | Not run. The file contains 8 `#[test]`-style functions by my count (6 behaviour tests + leak + timing); do not treat "7" as checked. |
| 16 | "V10.3 can safely begin after P0-A is committed" | **NOT ESTABLISHED** | See P0-1 and P0-2. |

---

## 3. Ranked findings

### P0 — fix or decide before starting V10.3

**P0-1. The compiler-unit ABI change is uncommitted, undocumented, and deviates from the approved design.**
Evidence: `lower_compiler.rs` (mtime 14:05) and `compiler_unit.rs` (14:24) postdate the last commit (10:49). `docs/STATE.md:7`, `docs/STUBS.md` ("V10.1-akseptansen er blokkert … avviser `throws`/`Result`") and architecture §8.5 describe a different state. §8.5 specified a dedicated `enum Kompileringsresultat { ok, feil }`; the implementation accepts the prelude `Result<[UInt8], String>` **and** keeps the legacy `[UInt8]` return (`lower_compiler.rs:50-61`) with a name-based check `t.name != "Result"` (`:276`) that would also match a user-defined enum named `Result`. `AGENTS.md §1` requires decisions in `docs/decisions.md` and a true `STATE.md`; neither exists for this change.
Recommendation: write the decision (D78: `Result` vs `Kompileringsresultat`; keep or drop legacy), update STATE/STUBS/§8.5, commit with the tests, *then* start V10.3. Make the `Result` check identity-based (prelude decl id), not name-based.

**P0-2. Nothing in this audit — or Clai's — can currently be re-verified: no toolchain, no git on this machine.**
Evidence: §Limitations. All "pass" and timing claims are second-hand.
Recommendation: install Command Line Tools + rustup + just (with Oliver's OK), then run `just check` on the *uncommitted* tree before committing P0-1; record real output in the report (AGENTS.md §2 "Bevis, ikke påstander").

### P1 — high impact, should be handled in V10.3 planning

**P1-1. Test time will break `just check`'s 300 s budget once the parser lands, and the cause is a build setting, not the language.**
Evidence: `justfile` wraps `cargo test --workspace` in a 300 s alarm. `lexer_varde.rs:201` and the six tests in `lexer_v10_2.rs` are plain `#[test]`s (not `#[ignore]`d) costing ≈107 s + ≈54 s (STATE.md, Clai). `Cargo.toml:29-30` raises `opt-level` only for `varde-syntax`; the interpreter `varde-wasm` (which executes the Varde-written compiler) runs at opt-level 0 under `cargo test`. A parser does more work per input than a lexer.
Recommendation: add `[profile.dev.package.varde-wasm] opt-level = 3` (expected large speed-up, **not measured**); batch/sample the differential corpus in `just check` and run the full corpus in `just test`/`ci` (Clai's 30-case idea is sound); keep the 253-case run in CI.

**P1-2. Several mutually independent sources of truth for diagnostics.**
Evidence: `compiler/diagnostics.varde` hand-copies codes from `crates/varde-syntax/src/messages.rs` (74 code mentions); STUBS says the parity test covers "the codes V10.2 uses" only. V10.3 adds E0100–E0128 and E0006.
Recommendation: before porting parser errors, make the parity test enumerate **all** codes in `messages.rs`, in both languages.

**P1-3. Error-recovery parity contract for the Varde parser is undefined.**
Evidence: result 6 in §2. Rust skips failed statements/members; doc says "Error node"; gate compares first error + position only.
Recommendation: write the contract in `decisions.md` before coding: for ok-files compare full AST dump; for err-files compare first error (code, span, suggestion) and, optionally, the *ordered list* of all errors up to the 50-error cap (`MAX_ERRORS`, `parser.rs:13,102`).

**P1-4. Determinism hazards for the `stage2 == stage3` gate.**
Evidence: Varde dictionaries are insertion lists (`lower.rs:3266`), so iteration order is deterministic today — good; but any future switch to hashing (the stated optimization) silently breaks byte-identical output. Rust side already uses `BTreeMap` in `Env` (STUBS V10 row).
Recommendation: add a lint/test forbidding hash-based collections in `compiler/` and in the stage0 paths feeding the bootstrap; keep "no hash iteration" from architecture §13 as an executable test.

### P2 — real debt, not blocking

**P2-1. (Corrected in Round 2) The patch *introduced* a leak in the legacy `[UInt8]` path.** HEAD released the returned array after `bytes_pack`; the working tree's legacy branch (`lower_compiler.rs:221-229`) does not. See R2-2. The leak test only exercises the `Result` path.

**P2-2. `[UInt8]` uses an 8-byte slot per byte.** `bytes_pack` reads `i*8` with `Load I64` (`rt.rs:1035-1041`). A 1 MB WASM output costs 8 MB of linear memory, plus the packed copy. The Varde-written backend (V10.5) builds its output this way. Recommendation: measure on the largest existing module before V10.5; consider a packed-byte array type or builder.

**P2-3. Gaps between `.vapi`, `HOST`, and `std/tindr.varde`.** `gate_attach`, `gate_reply_read`, `camera_open`, `video_*` exist in `api/*.vapi` but not in `HOST` (`lower_ui.rs:21-51`); `Lowerer::host` panics on unknown names. Make the sync test strict or have `host` return a `Diagnostic`. Add `gate_attach` to `docs/STUBS.md` (currently only media is listed).

**P2-4. Quadratic runtime primitives the Varde compiler will lean on.** Dictionary lookup O(n) (`lower.rs:3266`), `sortert()` O(n²), `s += "…"` O(n) per append (`docs/STUBS.md` rows). A symbol table or an output string in the Varde type-checker/backend is exactly the pattern that hits these. Plan: arena + sorted key table as already proposed in architecture §14.3; avoid string `+=` in hot paths.

**P2-5. Interpreter call-depth limits vs. a recursive-descent parser.** Rust parser limits: `MAX_DEPTH=100` (`parser.rs:11`), `MAX_HEIGHT=1000` (`:18`). The interpreter allows 10 000 frames (`varde-wasm/src/interp.rs:20`), enough for 100 nesting levels × ~12 precedence frames. **Correction (Round 2):** an earlier draft here claimed the mock host traps at 500–1000 recursion levels, taken from a stale `docs/STUBS.md` row. `varde-host-mock` runs programs on `varde-wasm` (`crates/varde-host-mock/src/lib.rs:10`), so the 10 000-frame limit applies and that concern is withdrawn. Still add a max-depth test (planned in architecture §5.3) so the margin is measured, not assumed.

**P2-6. Lexer numbers stored as spellings; `E0006` (float overflow) deferred.** `docs/STUBS.md` V10 rows, D77. Parser (V10.3) is where `u64`/`f64` conversion must land; the conversion in `rt.rs:673` is digit-by-digit `f64` and may differ in the last bit from Rust's parser ("ponytail" note). A differential test on `f64` literals will fail on some inputs unless the Varde `Float(...)` is made correctly rounded first.

**P2-7. Fuzzing is "never panics", not differential or coverage-guided.** `crates/varde-cli/tests/fuzz_smoke.rs` has parser/vapi/fmt/checker/codegen/host-boundary "never panics" targets (300 000 iterations in `just ci`); the V10.2 lexer fuzz uses 1 000 fixed seeds from a 56-piece pool (STUBS). No Rust-vs-Varde differential fuzz exists. Add one for V10.3 (token delete/duplicate/insert is already planned in §5.3), reusing the seed pool.

### P3 — hygiene

- **P3-1.** `varde/` nested duplicate (§0). Remove after you agree.
- **P3-2.** Untracked/unignored noise: `docs/clai-varde-deep-audit.md`, `.freebuff/`, `.impeccable/`, `varde/` are not in `.gitignore` (`target/` and `.DS_Store` only). Decide what to commit or ignore. (Tracked-state of `.freebuff`/`.impeccable` not verified; git unavailable.)
- **P3-3.** Stale paths in docs: STATE.md "Husk" says `~/Developer/varde`; repo now lives in `~/Documents/Prosjekter/varde`. Also `docs/clai-varde-deep-audit.md` (Appendix A) records the old path.
- **P3-4.** `benchmark_253_abi_calls_timing` (`compiler_unit.rs:271-293`) only prints; it asserts nothing and times an echo function, so it proves transport speed, not compile speed. Mark `#[ignore]` or add a loose bound.
- **P3-5.** Panic surface in library code: 126 `expect(`, 10 `unwrap()`, 5 `panic!` in `crates/*/src`; 8 `unsafe` (7 in `varde-selfhost/src/lib.rs`, 1 in `varde-wasm/src/interp.rs`). Counts are by text search (includes test-support/ comments), so treat as a map for review, not a defect list. `clippy` denies `todo!`/`unimplemented!` (`Cargo.toml`), which is fine.

---

## 4. Area-by-area answers (what you asked for)

- **Compiler architecture/correctness.** A Rust pipeline (`varde-syntax` → `varde-types` → `varde-ir` → `varde-wasmgen`) of ~28 k lines plus a Varde lexer/source map/diagnostics/fuzz (1 687 lines in `compiler/`). Implemented vs planned is cleanly recorded in `docs/STUBS.md`; the docs are unusually honest. Main inconsistency: the ABI change (P0-1).
- **Parser/AST readiness for V10.3.** The Rust parser is the reference; the design (arena + `NodeId`, `Error` node) is specified but the Varde AST file does not exist yet (`compiler/` has no `ast.varde`/`parser.varde`). Open items: P1-3, P2-5, P2-6, P1-2.
- **Runtime ABI & memory management.** Refcounted heap with 16-byte headers, immortal statics, constants centralised in `varde-rt`. ABI patch looks correct on paper (§2, rows 1-3); legacy path leaks (P2-1); byte arrays are 8× inflated (P2-2).
- **Self-hosting readiness.** Lexer done (differential, fuzz, determinism). Parser/typecheck/IR/backend not started; no bootstrap harness result beyond V9's "Rust compiler running as WASM". Language subset used by `compiler/lexer.varde` (structs, enums with payloads, arrays, strings, loops) is exercised successfully for a 1 066-line component, which supports Clai's "subset is sufficient" claim for the parser; it has not been shown for the type-checker.
- **Testing/fuzzing.** Strong breadth (spec corpus 6 870 asserts on two architectures, 107 ok + 75 err parse cases, 98 run files, never-panic fuzzers). Weakness: wall-clock (P1-1) and lack of differential fuzz (P2-7).
- **Performance/technical debt.** Compile-time target in AGENTS.md (100 000 lines < 5 s) was not re-measured; AOT within 2× of Rust was met after V7 (journal.md:601 reports 1.20–1.94×). Debt list: P2-2, P2-4, plus STUBS.md.

## 5. Recommended order before V10.3

1. Install the toolchain (needs your yes); run `just check` on the current uncommitted tree.
2. Resolve P0-1 (decision record, identity-based `Result` check, legacy path, docs) and commit.
3. Add `varde-wasm` opt-level (P1-1) and measure; split corpus tiers.
4. Write the error-recovery contract and complete the diagnostics parity test (P1-2, P1-3).
5. Start V10.3.

---

# Addendum — Round 2 (2026-11-21)

Legend used in this addendum: **[VERIFIED]** = observed directly in files, HEAD objects or by hashing; **[DERIVED]** = follows by reasoning from verified facts; **[ASSUMPTION]** = plausible but not shown; **[UNKNOWN]** = cannot be established without running code or asking you. Nothing was modified in the repo except this file. Note: you referred to `docs/v10-compiler-architecture.md`; the file is `docs/analysis/v10-compiler-architecture.md`.

**Method.** Without `git`, a small read-only object reader (Perl, in the session scratchpad) parsed `.git` (loose and packed objects, deltas included). It reproduced the commit log and HEAD tree, and hashed every working file as a git blob to compare with HEAD. It flagged exactly two modified tracked files and no false positives among ~300 others, which is good evidence that it is correct. It ignores `.gitignore` and the index, so it is a HEAD-vs-disk comparison, not a full `git status`.

## R2-1. The nested `varde/` directory

| Check | Result |
|---|---|
| `.git` directories (`diff -rq .git varde/.git`) | **[VERIFIED] byte-identical**: objects, packs, `HEAD` (`ref: refs/heads/v10`), all refs, reflog, **index** |
| Branch tip | both `v10` = `d9f73a9` ("Complete V10.2 …"); `main` = `b1f96da`; tags `v0`–`v9` and `v8.1`–`v8.5` identical |
| Working tree vs its own HEAD | **[VERIFIED]** same two modified files as the outer repo and the same untracked set (minus `varde/` itself) |
| Working tree vs outer tree (`diff -rq`, excluding `.git`, `.DS_Store`, `varde/`) | **[VERIFIED]** no differences at the time of the first audit round (it included Clai's report, which was byte-identical to the nested copy; this file has since been edited) |
| Tracked by the outer repo? | **[VERIFIED]** no: 879 files, all untracked; not ignored |
| Size | 10.4 MB |

Timestamps **[VERIFIED]**: nested dir created 2026-11-18 09:25:18; its files carry the same mtimes as the outer ones, including the uncommitted edits (`lower_compiler.rs` 14:05:56, `compiler_unit.rs` 14:24:42, Clai's report 14:17:26); both `.git` dirs were created 2026-11-21 17:32:44, which is when the project arrived on this machine.
**[DERIVED]** the nested tree is a snapshot taken after 14:24 on 2026-11-18, and no commit exists in it that the outer repo lacks. **[UNKNOWN]** how and why it was made (the directory is older than its contents, so it was probably an existing folder that was later overwritten by a copy), and whether you or a tool did it.
**Conclusion:** nothing in it is unique. It is safe to delete once you say so; nothing was changed.

Other repo-health facts found while comparing **[VERIFIED]**:
- `.git/refs/heads/v2.lock` is a stale lock file (created 2026-11-15 00:30) holding `efa136a` ("Finish V2 report …"). Branch `v2` has no ref, but tag `v2` exists and `main` merged v2 on 2026-11-14, so no history is lost; git will likely warn about a broken ref name. Cosmetic.
- `crates/varde-syntax/src/.impeccable/hook.cache.json` is a stray tool file inside a source directory (untracked). Untracked set outside `varde/`: `.DS_Store` ×5, `.freebuff/project-id`, `.impeccable/hook.cache.json`, the stray file above, and `docs/clai-varde-deep-audit.md`.

## R2-2. The two uncommitted changes (HEAD → working tree)

**What exists [VERIFIED].** Exactly two tracked files differ from HEAD `d9f73a9`; every other tracked file is identical:
- `crates/varde-ir/src/lower_compiler.rs` (198 → 293 lines, edited 2026-11-18 14:05)
- `crates/varde-cli/tests/compiler_unit.rs` (125 → 293 lines; 4 → 8 `#[test]`s, edited 14:24)

**What changed in `lower_compiler.rs` [VERIFIED]:**
1. `kompilere` may now return `Result<[UInt8], String>` (new `is_result_bytes_string`) **or** the old `[UInt8]`; error text updated.
2. **The `|| function.throws` rejection was deleted.** HEAD refused `throws` functions; the working tree accepts them.
3. `varde_compile` now releases the previous `compiler_result` and `compiler_error` before each run. HEAD only zeroed the globals, so each call leaked the previous result string (a real HEAD bug, confirmed by reading HEAD lines 105-113).
4. For `Result`: reads the tag at `HEADER`, `ok` → loads the array pointer at `HEADER+SLOT`, `bytes_pack`, stores it in `compiler_result`, releases the enum, returns 0; otherwise → loads the `String` pointer, **retains** it, stores it in `compiler_error`, releases the enum, returns 1.
5. Legacy `[UInt8]` branch: `bytes_pack`, store, return 0 — **without the `release(ret)` that HEAD had**.
6. Doc comment lists status 0/1/2.

**What changed in `compiler_unit.rs` [VERIFIED]:** the old `ECHO` fixture is renamed `ECHO_LEGACY`; new fixtures `ECHO_RESULT`, `ECHO_RESULT_ERROR`, `ECHO_RESULT_DYNAMIC_ERROR`; new tests for ok-path, error-path (status 1, message contains "compiler error", empty result), a 5×3 live-block leak check, and a print-only 253-call timing test.

**Why [DERIVED/ASSUMPTION].** The purpose matches D76 ("a compiler error needs its own status and diagnostic format") and Clai's report §2/§7, which describes exactly these edits as the "P0-A patch". That makes the change **purposeful and coherent**; the edits to the two files are consistent with each other. Whether it is *intentional on your part* is **[UNKNOWN]**: no commit, decision record or STATE entry exists, and D76 explicitly assigns the work to V10.1b, not now.

**Defects in the patch [VERIFIED by reading; runtime effect not executed]:**
- **(a) Unsound acceptance of `throws`.** Throwing functions report errors through a global error register that every caller must check after the call (`lower.rs:6399-6410`, `check_error`; decisions D27). `compiler_entry` calls `compile_fn` and never checks `self.err`. **[DERIVED]** a `kompilere` that throws would leave the register set and `ret` undefined; the code would then read a tag from `ret+16`; the stale register would poison later calls. No test covers it. HEAD was safe because it rejected `throws`.
- **(b) Leak regression** in the legacy path (item 5 above).
- **(c) Name-based type check** `t.name != "Result"` (`:276`) accepts any user type named `Result` with two arguments.
- **(d) Tests are weak where it matters:** they do not assert the status-1 text format (only `contains`), do not cover `throws`, do not cover the legacy leak, and the timing test asserts nothing.
- **(e) Consumers of the legacy signature remain:** `crates/varde-cli/tests/bootstrap.rs:21` (`FIXTURE`) still uses `-> [UInt8]`; removing the legacy path would break it unless it is changed too.
- **[ASSUMPTION]** Clai's claim that all `compiler_unit` tests pass: not executed. The leak counts it quotes (`live` = 2/1/2) are consistent with the code as read.

## R2-3. The compiler-unit ABI discrepancy

**Where each source stands [VERIFIED]:**

| Source | Varde return type of `kompilere` | `throws` | Compile-error status | When |
|---|---|---|---|---|
| Code at HEAD | `[UInt8]` only | rejected | none: always 0 (2 for bad input) | built in V10.1a |
| Working tree (uncommitted) | `Result<[UInt8], String>` **or** `[UInt8]` | **accepted, unhandled** | 1, text in error buffer | now |
| `docs/STATE.md:7`, `docs/STUBS.md:105`, `docs/milestones/v10.md:31,55`, `docs/decisions.md` D76, `docs/journal.md:739` | describe HEAD ("rejects `throws`/`Result`, always status 0"); say the ABI needs an error status and a diagnostic format, as a V10.1b task | — | needed, unspecified type | V10.1b |
| `docs/analysis/v10-compiler-architecture.md` §8.5, §9 (V10.5 item 5), §13, §14.5 | `enum Kompileringsresultat { ok([UInt8]) feil(String) }` | not mentioned | 1 = `feil`, text "same format as `Diagnostic::report`", multi-line | "implemented as part of V10.5/V10.1b, **not in this documentation round**"; must exist before the hello gate |
| `docs/FOR-TINDR.md:29`, `crates/varde-selfhost/src/lib.rs` | (Rust, not a Varde type) | — | 0 = module ready, 1 = source error, 2 = invalid input; diagnostics are English UTF-8 | already shipped V9 contract with Tindr |

**Findings:**
- **[VERIFIED]** The two layers must be kept apart. **Layer 1 (host-facing):** exports, buffers and status codes 0/1/2 are already a contract with Tindr (V9). The working tree satisfies it; every option below does too. **Layer 2 (Varde-facing):** which type `kompilere` returns. Only this is undecided.
- **[VERIFIED]** The only written design for layer 2 is `Kompileringsresultat`. **No document approves `Result<[UInt8], String>`**, and no decision record explains deviating. It also moves the work from V10.5 to now, against the doc's own sequencing.
- **[ASSUMPTION]** The architecture doc was accepted by you: its §15 gate says it is approved when criteria are met, and V10.2 then proceeded on it; there is no explicit approval record.
- **[DERIVED]** "Which is correct" cannot be settled by the code, because both designs produce the same host-visible behaviour. It is a design decision with consequences (below). Not chosen, per your instruction.

**Options and consequences:**

| Option | What it means | Consequences |
|---|---|---|
| **A. `Kompileringsresultat` (architecture §8.5)** | A dedicated enum owned by the compiler package; case order `ok`, `feil` | + follows the approved doc; + own type is free to grow (e.g. `feil([Diagnostikk])`); + no clash with user `Result`. − the entry must recognise a type declared in user/compiler code (by name or by shape), so it needs the same identity check problem solved; − the working-tree code and its tests must be reworked; − the type lives outside the prelude, so the stage0 Rust compiler and the Varde compiler must both know it. |
| **B. Prelude `Result<[UInt8], String>` (working tree)** | Reuses the prelude enum | + already implemented and partly tested; + idiomatic, composes with `match`; no new type. − contradicts the written design; − case names `ok`/`err` rather than `ok`/`feil`; − identity must be made declaration-based, not name-based; − the error is a plain `String`: same limitation as A. |
| **C. `throws` + `[UInt8]` return** | Error via the existing D27 mechanism; entry checks the error register | + parse/typecheck stages can `try`/`throw` without wrapping; + closest to how the Rust code uses `Result` + `?`. − the thrown value is an `Error` protocol value, so the entry must convert it to text (dynamic dispatch or a required `beskrivelse`); − unwinding releases only the temporaries the lowering tracks; STUBS.md row 15 says coverage is partial and "can leak" for some expressions, which threatens the `varde_live == 0` gate; − nothing implemented yet. |
| **D. Keep the legacy `[UInt8]` as well** | Dual signature | + `bootstrap.rs` fixture keeps working. − two ABIs to maintain, the legacy one cannot report errors, and must be re-fixed (leak). |
| **E. Structured diagnostics** (`feil([Diagnostikk])` with code, span, message) | Entry serialises to text, or a new binary format | + enables bilingual output chosen by the host and per-error spans; − larger change; − a format beyond the one Tindr currently expects; best treated as a later additive step on top of A or B. |

All options need: a decision record (D78), updates to STATE/STUBS/milestone/§8.5, a test for the exact error-text format, and the `throws` question answered (reject as in HEAD, or support properly).

## R2-4. Test duration and keeping the suite practical for V10.3

**Verified facts.**
- **[VERIFIED]** 106.47 s for `varde_lexer_matches_rust_on_corpus` is recorded as pasted `cargo test` output in `docs/reports/v10.2.md:95` and in `STATE.md`; Clai measured 107.61 s separately. Two recorded runs agree within 1 %. **[UNKNOWN]** I could not reproduce them here.
- **[VERIFIED]** The corpus is 253 files (22 examples + 107 ok + 75 err + 49 run) plus 4 synthetic cases = **89 180 bytes**, so about **0.42 s per file and 1.2 ms per source byte**. All cases run in one generated Varde `main` (`lexer_varde.rs:228-231`) on `varde-wasm` through `varde-host-mock` with a fuel budget of **2·10¹⁰**, 200× the default `FUEL = 100 000 000` (`host-mock/src/lib.rs:13`). The test's own comment says the lexer "is deliberately written with value arrays and string concatenation".
- **[VERIFIED]** `just check` wraps `cargo test --workspace` in a **300 s** alarm; the two V10.2 test files are not `#[ignore]`d, so they run there (~106 s + ~54 s per STATE.md, i.e. over half the budget, before any other test).
- **[VERIFIED]** `Cargo.toml` raises `opt-level` only for `varde-syntax`; `varde-wasm` (which executes the Varde compiler) uses the default dev level.

**Why 1.2 ms/byte is slow, from the Varde source [VERIFIED by reading; share of time ASSUMED].** `compiler/lexer.varde` rebuilds constant tables on every call: `symbol_at` builds a 45-element string array and calls `starts_at`, which does `text.bytes` (allocating an array at 8 bytes per byte) once per candidate; `english_keyword` builds a 40-element array per identifier; `norwegian_keyword` builds 35 two-element arrays per identifier. That is thousands of allocations per token. **[ASSUMPTION]** these allocation patterns plus a non-optimised interpreter explain most of the time; the split between compile time of the driver and run time is **[UNKNOWN]**.

**Projection for V10.3 [ASSUMPTION, unmeasured].** A parser does more work per token than the lexer, and V10.3 also needs a differential check of ASTs. If it costs 2–5× the lexer, the corpus alone would take 200–500 s at today's speeds, over the whole `just check` budget. Treat this as a risk to be measured, not a prediction.

**Recommended structure (nothing implemented):**
1. **Tiers.** *Fast (`just check`, target ≤ 60 s for the new parser tests):* all 75 err cases (14.7 KB, tiny) checked for first error + position, plus **one ok case per `// rule:` tag** (every case file has a `rule:` header; `parse_cases.rs` already reads them). *Full (`just test`):* the whole corpus. *CI (`just ci`):* full corpus + differential fuzz + bootstrap.
2. **Parallel batches.** Split the single driver into N generated `main`s (e.g. by hash of file name) as separate `#[test]`s so cargo runs them on several cores; each has its own instance, output is deterministic, and `VARDE_LEXER_CASE`-style filters already exist. **[ASSUMPTION]** near-linear speed-up on an 8–10-core machine.
3. **Build setting.** Add a dev-profile override for `varde-wasm` (as `varde-syntax` already has). **[ASSUMPTION]** large speed-up for an interpreter; magnitude must be measured.
4. **Fix the lexer's per-call tables** (static/first-byte dispatch) before the parser copies the same style; this also cuts every later stage's cost. It touches V10.2 code, so it needs your approval.
5. **Measure first.** Once a toolchain exists: time `compile` vs `run` of the driver separately, record fuel consumed (not just the budget), then re-time with (3) and (2). Add per-batch timing to the test output so regressions are visible.
6. **Separate timeouts.** Give corpus tests their own budget rather than raising the 300 s `check` alarm.

## R2-5. Parser error recovery: what the Rust parser does and a concrete design

**What the reference does [VERIFIED, `crates/varde-syntax/src/parser.rs`]:**

| Mechanism | Behaviour | Where |
|---|---|---|
| Error type | `R<T> = Result<T, Diagnostic>`; the first error in a construct aborts that construct (`?`) | throughout |
| Collection | `record(d)` appends to `errors`, but drops `d` if the previous error has the **same start offset**; `gave_up` | `:297-306` |
| Cap | more than `MAX_ERRORS` (50) → `gave_up`, cursor jumps to EOF; final list is truncated to 50 plus one sentinel "too many errors; stopping after 50" at the 51st error's span | `:102-105, 302-305` |
| Statement/member recovery | `skip_statement(from)`: consume tokens until a newline at bracket depth 0 (after `from`), a `;` at depth 0 (consumed), or an unmatched `}`; always consumes the token at `from` (guarantees progress) | `:312-331`, used at `:919, :1187` |
| Declaration recovery | `skip_item(from)`: skip to the next line that starts a declaration at the outermost level (an open `{` hides it) | `:334-…` |
| Keyword-typo hint | after `sep()` fails with "unknown word"/"is a Norwegian keyword", also skip the statement | `:443-445, :1190-1196` |
| Nodes for errors | **none for statements or members**: failed ones are dropped; the only error node is `ExprKind::Error` for a lexer error token | `ast.rs:214, 272`; `parser.rs:1663` |
| Lexer interplay | a parse error on a line that also has a lexer error is discarded; the union is **sorted by start offset** (stable) before capping | `:89-105` |
| Speculation | only two places: closure head (`save = p.pos`, restore on failure, `:1858-1865`) and string interpolation (token vector and cursor swapped for a sub-lex, `:1754-1769`) | |
| Limits | nesting 100, expression height 1000, with fixed messages | `:11, :18, :529, :1365` |
| Test oracle | an err case checks the **first** error's message and `line:col` (`// error:`, `// at:` headers) | `parse_cases.rs` |

**Consequences [DERIVED]:** the observable "first error" is the one with the smallest start offset *after* filtering and sorting, not the first recorded; a Varde parser that reports errors in discovery order or forgets the lexer-line filter will diverge on some of the 75 err cases. The architecture doc's "an `Error` node where a construct is missing" (§4.3, §5.3) **does not describe the Rust parser**, so following it would create the AST-shape mismatch Clai warned about.

**Recommended design for V10.3 (a recommendation, not a decision):**
1. **Mirror the Rust algorithm exactly** (panic-mode with statement/member/item synchronisation). It is the oracle and its behaviour is already specified by 182 cases. Do not invent a second strategy in the same milestone.
2. **Error value and control flow:** one `Diagnostic` value (code, span, message, optional suggestion), propagated with explicit `Result`-style returns or `throws`. Prefer explicit returns unless the `throws` temporaries-leak gap (STUBS.md row 15) is closed, because the `varde_live == 0` gate would catch leaks only after the fact.
3. **Arena discipline:** record `mark = arena.len` before each statement/member/closure-head attempt; on error `arena.truncate(mark)`. No statement-error nodes. `Uttrykk.feil` only where the lexer produced an error token. (This is Clai's verified condition, now tied to the Rust code.)
4. **Interpolation without copying:** Varde arrays are value types. Swapping token arrays per interpolation copies them. Lex interpolations into one shared token pool and give the parser a `[from, to)` window instead of swapping vectors.
5. **Port the post-processing as a separate, testable function:** dedupe by identical start, lexer-line filter, stable sort by start, cap 50 plus sentinel. Unit-test it on its own.
6. **Progress and limit guarantees as tests:** every recovery path consumes at least one token (a fuzz-checked invariant), nesting 100 / height 1000 with the same messages, ≤ 51 errors, errors sorted, two runs identical.
7. **Differential contract:** ok files → byte-identical canonical AST dump. Err files → start with the milestone gate (first error message, line:col), and ratchet to the **full ordered error list** (message, start, end, suggestion) once green, since the same algorithm should make that achievable. Add a differential token-mutation fuzz that compares error lists.
8. **Alternative kept for later:** error nodes everywhere (the doc's design) are better for a future Varde language server and for type-checking broken code, but they break exact differential comparison on error files. They can be added later as an additive `Setning.feil` once Rust is no longer the oracle.

## R2-6. Decisions that need your approval before V10.3 can begin (in priority order)

1. **ABI return type for `kompilere` and when to do it** (R2-3): A `Kompileringsresultat` per the approved doc, B prelude `Result` (what the working tree does), C `throws`, with or without the legacy `[UInt8]`. Also: do it now or at V10.5/V10.1b as the doc says.
2. **What to do with the uncommitted patch:** keep and fix forward (restore the `throws` rejection or handle the error register, fix the legacy leak, add a status-1 text test), park it on a `wip/` branch, or revert to HEAD. Until decided, the tree contains an unsound acceptance of `throws` (R2-2 a).
3. **Parser recovery contract** (R2-5): mirror the Rust parser (no statement error nodes), or build the doc's error-node design now; and how strict the err-file differential is (first error only, or the full list).
4. **Test-suite policy:** approve (a) fast/full/CI tiers with separate timeouts, (b) parallel batches, (c) a dev-profile optimisation setting for `varde-wasm`, and (d) rewriting the lexer's per-call tables, which edits V10.2 code. This is the main lever for keeping `just check` under 300 s.
5. **Install the toolchain** (Xcode Command Line Tools, rustup at the pinned version, just). Without it none of the numbers above can be re-measured and the patch cannot be tested.
6. **Float literal policy for V10.3:** the lexer keeps spellings (D77); the parser must produce `f64`/`u64` values and E0006. Either require a correctly rounded `Float("…")` first (the current one is digit-by-digit and may differ in the last bit, `STUBS.md`), or compare spellings in the differential test.
7. **Documentation and decision records:** authorise updating `STATE.md`, `STUBS.md`, the milestone file, a new D78, and the architecture doc (§8.5, and §4.3/§5.3 if option 3 chooses mirroring).
8. **Repository hygiene:** delete the nested `varde/`; decide what to commit or ignore (Clai's report, `.freebuff/`, `.impeccable/`, the stray `crates/varde-syntax/src/.impeccable/`); remove the stale `.git/refs/heads/v2.lock`; on which branch the above is committed.

---

# Addendum — Round 3 (2026-11-21): decision "dedicated `Kompileringsresultat`" and implementation plan

**Status of this section: PLAN ONLY. No file other than this report was touched; nothing was committed, reverted or discarded; the uncommitted patch is exactly as found. Awaiting your approval before any code change.** Same legend as Round 2: **[VERIFIED]**, **[DERIVED]**, **[ASSUMPTION]**, **[UNKNOWN]**.

## R3-0. The decision (recorded as given)

- The compiler unit returns a dedicated `Kompileringsresultat` enum (architecture §8.5). It is the long-term ABI.
- The generic prelude `Result` must **not** become the permanent compiler-unit ABI.
- Host-facing status codes 0/1/2 stay compatible with the Tindr contract.
- Proposed record: **D78** in `docs/decisions.md` (next free number; D77 is the latest referenced in STATE.md) **[ASSUMPTION: numbering]**. This also resolves item 1 of the Round-2 decision list; items 2–8 there remain open except where noted below.

## R3-1. The three defects, re-verified against the current source

All three are **[VERIFIED]** in `crates/varde-ir/src/lower_compiler.rs` as it is on disk now:

1. **`throws` accepted and ignored.** The word `throws` does not occur anywhere in the file (grep: 0 hits). The validity check at lines 56-61 is `!one_string || !(returns_result_bytes || returns_legacy_bytes) || function.is_async`; HEAD's version ended `|| function.throws`. After `b.call(compile_fn)` (line 176) nothing reads the error register, whereas every ordinary caller does (`check_error`, `lower.rs:6399-6410`, D27). **[DERIVED]** a throwing `kompilere` leaves the register set, the entry decodes an undefined `ret`, and the stale register affects later calls. No test exercises it.
2. **Missing release in the legacy path.** The legacy branch (lines 221-229) is `bytes_pack` → store → return 0. HEAD did `bytes_pack` then `release(bytes)`; the working tree has no `release` in that branch (the only `release` calls are at lines 118, 127, 168, 204, 217). `bytes_pack` borrows its argument (`rt.rs:1017-1018`), so the returned array leaks once per call. The new leak test only uses the `Result` fixture.
3. **Name-based `Result` detection, and worse than stated.** Line 276: `t.name != "Result"`. Additionally, the code hard-codes tag `0` as "ok" (line 187) and the payload offset as `HEADER + SLOT` (lines 196, 210) instead of deriving them. **[VERIFIED]** the lowering itself derives tags from declaration order and offsets from `case_offset(j) = HEADER + SLOT*(j+1)` (`lower.rs:638-640`, `enum_cases` at `:1341`, tag = position in `cases`). So a user enum named `Result` with `err` declared first would be decoded with the wrong tag. A second finding: `Result` is not in the checker's `KNOWN` list (`varde-types/src/check.rs:21-49`), so "verified identity" for it would have required changing the types crate; this becomes moot under the decision.

## R3-2. How `Kompileringsresultat` integrates with the existing ABI

**Source-level contract** (from architecture §8.5, unchanged):
```varde
enum Kompileringsresultat {
    ok([UInt8])
    feil(String)
}

kompilator Varde {
    fn kompilere(kilde: String) -> Kompileringsresultat
}
```

**Where the enum lives. [Recommendation]** In the *compiler package*, next to the unit (as the doc shows), not in `std/`. Reasons: (i) the Varde-written compiler must eventually build and type-check itself; a type in `std/prelude.varde` would be one more thing the V10.4 checker must special-case; (ii) the prelude is global, so every user program would gain a reserved name; (iii) the doc's example declares it beside the unit. For the ABI task the enum is declared **inline in the test fixtures**; the production declaration arrives with the real unit in V10.5 (no new file under `compiler/` is needed now, which also keeps the lexer test package unchanged since it copies every `compiler/*.varde`).

**Recognition (replaces `is_result_bytes_string`).** A function `compiler_abi(ty) -> Option<AbiEnum>`, using only the checker's resolved `TyId` of `function.ret` (never a name lookup). It must verify structurally, using `env.ty_info`/`enum_cases` as `lower.rs` already does:
- `Ty::Named(decl, args)` with `args` empty, `Decl::Type` of `Kind::Enum`, no generics;
- name is exactly `Kompileringsresultat` (reserves the contract name and gives a precise error for look-alikes);
- exactly two cases: `ok` with one field of type `[UInt8]`, `feil` with one field of type `String` (field labels allowed);
- computes **`ok_index` and `feil_index` from declaration order**; they are never hard-coded. Case order is therefore free; a test proves it.
- Any mismatch produces a diagnostic on the function span quoting the required declaration, including a specific hint when the return type is the prelude `Result` ("the compiler unit no longer accepts `Result`; declare `enum Kompileringsresultat { ok([UInt8]) feil(String) }`").

**Lowering of `varde_compile` (the three paths).** Entry prologue, input checks and status-2 paths are unchanged. After `call compile_fn → ret` (an owned enum block, RC 1):

| Path | Steps | Result |
|---|---|---|
| `tag == ok_index` | `arr = load32(ret + case_offset(0))` → `out = bytes_pack(arr)` (borrows `arr`) → `compiler_result = out` → `release(ret)` (its drop function releases `arr`) → return **0** | result buffer set, error buffer empty |
| `tag == feil_index` | `msg = load32(ret + case_offset(0))` → `retain(msg)` → `compiler_error = msg` → `release(ret)` → return **1** | error buffer set, result buffer empty |
| invalid input | unchanged: static string into `compiler_error`, return **2** (static strings are `IMMORTAL`, so the next call's release is a no-op) | result buffer empty |

Use the existing `case_offset` helper (visible to the child module) rather than `HEADER + SLOT` literals. Keep the prologue that releases the previous result/error buffers (this fixes a real HEAD leak: HEAD zeroed the globals without releasing). Ownership invariants to assert in tests: after any call exactly one of {result, error} is non-empty (status 0/1), both empty or error only for status 2, and `varde_live` returns to its baseline plus the live buffers.

**`throws` (fix for defect 1).** Restore HEAD's rejection `|| function.throws` with a clear message. Rationale: the decision says nothing about supporting `throws`; rejecting keeps the entry free of error-register handling, and an infallible entry cannot be poisoned. (A `throws` function can still exist *inside* the compiler; `kompilere` just must handle it with `do/catch` and return `feil(...)`.) Supporting `throws` at the entry stays an option for later; it would need a check of `self.err` after the call and a conversion of the `Error` value to text.

**Legacy `[UInt8]` (fix for defect 2).** Restore `release(ret)` after `bytes_pack`. Whether the legacy form stays at all is an open sub-decision (R3-7, item 1). Default proposal: keep it for the remainder of V10.1–V10.4 (the bootstrap fixture and four tests use it), mark it deprecated in the diagnostic text, and remove it when V10.5 lands the real unit.

## R3-3. Placement: V10.3, V10.5, or its own step?

**Findings [VERIFIED]:** `docs/milestones/v10.md` lists "an ABI status for compiler errors" under the still-open **V10.1** acceptance chain; D76 calls it "a V10.1b task, not V10.2"; architecture §8.5/§14.5 says it "must exist before the V10.1b gate" but "can be implemented together with V10.5", and lists it as V10.5 task 5. The hello gate itself runs only after V10.5. V10.3's own deliverables (parser, AST, error recovery, differential) do not touch the ABI: the lexer differential is driven by a generated `main`, not by the unit, and the parser tests will be too.

**Recommendation: a separate small slice, "V10.1b-ABI", done *before* V10.3 starts, not as part of V10.3 and not deferred to V10.5.** Reasons:
- The work is already ~80 % written and sitting uncommitted. Carrying it through V10.3 violates `AGENTS.md` ("the repo must always build", commit when green) and lets it drift from the docs.
- It is independent of the parser, small (see R3-5) and fully testable now with identity fixtures.
- Doing it at V10.5 would put an ABI change, new tests and doc updates on the critical path of the milestone that already carries the backend and the hello gate.
- What **stays** in V10.5: the Varde compiler actually returning `feil(...)` with real diagnostics in `Diagnostic::report` format, and the hello gate.

**If you prefer strict doc sequencing instead:** park the patch outside `v10` (a `wip/` branch, or a saved patch file), keep HEAD's ABI through V10.3/V10.4, and implement the plan below in V10.5. Cost: an unexercised ABI until the end, plus the earlier-noted doc/code drift risk contained on the wip branch. Both are acceptable; the slice-now option is lower risk.

## R3-4. Compatibility with the Tindr status codes

**Contract today [VERIFIED]** (`docs/FOR-TINDR.md:26-32`, `crates/varde-selfhost/src/lib.rs`): exports `varde_input_ptr`, `varde_input_capacity` (4 MiB), `varde_compile(len) -> i32`, `varde_result_ptr/len`, `varde_error_ptr/len`; status 0 = module ready, 1 = source error (UTF-8 diagnostics, English), 2 = invalid input (too large or not UTF-8); buffers valid until the next `varde_compile`.

**Preservation rules for the plan:**
1. Export names, parameter/result types and the 4 MiB capacity do not change. Add a test asserting the exact export list and signatures of a `kompilator` module.
2. The enum is an internal Varde-level type: it never crosses the host boundary; the host only sees status + the two buffers. Status mapping is exactly `ok → 0`, `feil → 1`, input rejection → 2. There is no status 3 and no new binary format.
3. Buffer semantics match the Rust module: on 0 the error length is 0; on 1 and 2 the result length is 0; contents are UTF-8 for errors.
4. **Error-text format.** The Tindr text for status 1 is "UTF-8 diagnostics, English". Architecture §8.5 asks for the `Diagnostic::report` format (code, message, position, source line with marker, suggestion). The ABI task only guarantees *passthrough* of the string the unit returns (tested byte-exact); producing real report-format text is V10.5 work (it depends on the Varde parser/typechecker and on `compiler/diagnostics.varde`). **[ASSUMPTION]** Tindr treats the buffer as opaque text; `FOR-TINDR.md` supports that reading but no Tindr code was inspected.
5. **Conformance check against the Rust reference.** `crates/varde-cli/tests/selfhost.rs` already drives the Rust `varde-selfhost` module through the same exports (its `compile()` helper, lines 120-148). Add one small shared driver that runs the same status/buffer invariant checks against both the Rust module and a Varde unit. The Rust-module side needs the `wasm32-wasip1` build, so it runs under `just selfhost` (the existing `#[ignore]` + `VARDE_SELFHOST_WASM` mechanism), not under `just check`.
6. `docs/FOR-TINDR.md` needs **no contract change** and no version bump; add nothing there unless you want an explicit "unchanged" note (the project rule requires a note only when the contract changes).

## R3-5. Everything affected

**Code**
- `crates/varde-ir/src/lower_compiler.rs`: the only production code change (remove `is_result_bytes_string`, add `compiler_abi`, restore `throws` rejection and legacy release, use `case_offset`, derive tags). Possibly make `case_offset` `pub(super)` if the compiler complains **[ASSUMPTION: it is visible already, private fns are visible to child modules]**.
- No change expected in `varde-types` (no `KNOWN` entry, no new `Kind`), `varde-syntax` (the `kompilator` keyword and unit grammar stay), `varde-wasm`, `varde-aot`, `varde-rt`, `varde-host-mock`, `crates/varde-selfhost`, the LSP, `std/`, `api/*.vapi`.

**Tests**
- `crates/varde-cli/tests/compiler_unit.rs`: rewrite fixtures to `Kompileringsresultat`; keep legacy fixtures if legacy stays. New/changed tests: ok path (status 0, bytes, empty error); feil path (status 1, exact text, empty result); status 2 paths with the result/error invariants; **alternating ok/feil/ok on one instance** (a content-dependent fixture, e.g. empty source → `feil`) with constant `varde_live`; case-order independence (`feil` declared before `ok`); rejection of `throws`; rejection of prelude `Result` with the guiding message; rejection of near-miss enums (wrong name, extra case, generic, wrong payload types); legacy leak test (if legacy stays); exact export-list test. Replace the print-only timing test with an asserting one or mark it `#[ignore]`.
- `crates/varde-cli/tests/bootstrap.rs:21` (`FIXTURE`): unchanged if legacy stays; must migrate if it goes.
- `crates/varde-cli/tests/selfhost.rs`: add or reuse the conformance driver (ignored, needs the wasi build).
- Unchanged but must stay green: lexer tests (they copy `compiler/*.varde`; no file is added there), `package.rs`, `examples.rs`.

**Documentation (norwegian ones in Norwegian per `AGENTS.md`)**
- `docs/decisions.md`: add D78; note it refines D76.
- `docs/STATE.md:7` and the "Blokkert" line; `docs/STUBS.md` rows at line 101 and 105 ("accepts only `[UInt8]`, rejects `throws`/`Result`, always status 0" becomes outdated); `docs/milestones/v10.md` lines 31 and 55; `docs/analysis/v10-selfhost.md` lines 61 and 148-149; `docs/journal.md` (new round entry); `docs/developing-no.md`/`developing-en.md` (the V10 status paragraph); architecture doc `docs/analysis/v10-compiler-architecture.md` §8.5/§9/§14.5: **already correct for the decision**; edit only to record that the ABI slice moved ahead of V10.5 and where the enum is declared.
- A `docs/reports` entry is not needed until the slice is graded; AGENTS.md §3 asks for a report per milestone, so a short `docs/reports/v10.1b-abi.md` is recommended **[ASSUMPTION: whether a sub-step needs its own report is your call]**.

**ABI boundaries (four of them)**
1. Varde source ↔ lowering: the `kompilere` signature and the enum shape (new strict check).
2. Lowering ↔ runtime layout: enum block layout, `case_offset`, `bytes_pack`, retain/release (reuse, no layout change).
3. WASM module ↔ host: exports/status/buffers (unchanged, protected by tests).
4. Host ↔ Tindr: `FOR-TINDR.md` contract and the Rust `varde-selfhost` reference (unchanged, protected by the conformance driver).

## R3-6. Safe migration plan for the uncommitted patch (no step has been executed)

Nothing is reverted or discarded at any point; the patch is transformed forward.

0. **Preserve first.** Save the current diff as a patch file outside the repo (and, with your OK, a `wip/clai-result-abi` branch holding it verbatim). This keeps Clai's original work recoverable and makes every later change reviewable against it.
1. **Tests first, red.** On `v10`, write the new `compiler_unit.rs` tests against the `Kompileringsresultat` design (R3-5). Expect the new tests to fail against the current tree: that proves they test the right thing.
2. **Fix the three defects and swap the ABI** in `lower_compiler.rs` in one small commit: restore `|| function.throws`; restore legacy `release(ret)`; delete the `Result` path and name check; add `compiler_abi` and the tag/offset derivation. Run `just check` (and the new tests) until green.
3. **Conformance driver** and export-list test; run `just selfhost` once.
4. **Docs commit:** D78, STATE, STUBS, milestone, analysis, journal, developing-*.
5. **Full gate:** `just ci` (the lexer corpus is ~106 s; unchanged by this work). Commit only when green, per `AGENTS.md`.
6. **Report:** short report with the real test output pasted in, as `AGENTS.md` §2 requires.

Preconditions **[VERIFIED: currently missing]**: a Rust toolchain (rustup at `rust-toolchain.toml`'s 1.99.1), `just` and a working `git` (Xcode Command Line Tools). Step 1 onward cannot run without them (Round-2 item 5).

**Estimated size [ASSUMPTION]:** ~100 changed lines in `lower_compiler.rs`, ~300 lines of tests, ~8 doc files.

## R3-7. Risks and open points

| # | Risk / open point | Mitigation |
|---|---|---|
| 1 | Keep or drop the legacy `[UInt8]` form | Default: keep, fix the leak, remove at V10.5 acceptance. Dropping it now forces a change to `bootstrap.rs` and four older tests. **Needs your call.** |
| 2 | `kompilere` that uses `throws` internally (V10.3+ code will) | Allowed internally; the entry rejects only a `throws` `kompilere` itself. Document the `do/catch → feil(...)` pattern in the D78 text. |
| 3 | Enum declared in the compiler package but the unit and the enum must be in the same package namespace | Multi-file packages share one namespace (STUBS V10 row); a test with the enum in a second file confirms it. |
| 4 | Strict name `Kompileringsresultat` is a reserved identifier for compiler units | Intentional; error message quotes the exact declaration. English alias is **not** proposed (identifiers are not bilingual). |
| 5 | Error text is opaque at the ABI level; `Diagnostic::report` format is only enforced at V10.5 | Passthrough test now; format test in V10.5 gate. |
| 6 | Un-runnable on this machine until the toolchain is installed | Install first; otherwise the plan can't be validated. |
| 7 | Doc drift again if D78 is skipped | D78 and the STATE/STUBS edits are part of the same slice (step 4), not a follow-up. |
| 8 | Differential timing: this slice adds ~8 fast tests, no corpus | No effect on the V10.3 test-budget problem (Round 2, R2-4). |

**Open sub-decisions for you (new in this round):** (1) legacy `[UInt8]` keep/drop; (2) enum declared in tests only now (recommended) vs. a real `compiler/abi.varde` now; (3) placement: slice-now (recommended) vs. strict V10.5; (4) whether a separate `docs/reports/` entry is wanted for the slice; (5) approval to create the `wip/clai-result-abi` branch for step 0.

---

# Addendum Round 4 — approved ABI slice implemented (2026-11-22)

**Update to the scope rule above:** from this round on, source, tests and docs *were* changed, under Oliver's explicit approval of the ABI slice. Rounds 1–3 remain read-only analysis.

## R4-1 Decisions approved by Oliver
1. Keep legacy `-> [UInt8]` until V10.5. 2. Declare `Kompileringsresultat` inline in tests (no `compiler/abi.varde`). 3. Separate, focused ABI step before V10.3. 4. Separate report under `docs/reports/` (`docs/reports/v10.1b-abi.md`) plus this audit kept updated. 5. Branch `wip/clai-result-abi` preserves the old uncommitted patch verbatim.

## R4-2 Blocker and how it was lifted
Git and the Rust toolchain were missing. Per the instruction, the patch was first backed up outside the repo (`~/Documents/Prosjekter/varde-backup-clai-result-abi/`, SHA-256 verified). After Oliver approved the installs (Xcode Command Line Tools, rustup 1.99.1 with the pinned targets, just 1.59.0), `wip/clai-result-abi` was created (commit `0e294c3`, file hash equal to the backup) and work continued on `v10`.

## R4-3 Result of the three verified defects (R3-1)
| Defect | Status | Test |
|---|---|---|
| `throws` no longer rejected | Fixed: rejected with a message naming `kompilere` and `throws` | `a_throwing_compiler_function_is_rejected` |
| Missing `release` in legacy path | Fixed | `legacy_bytes_signature_releases_the_returned_array` |
| `Result` recognised by name | Fixed: structural check (`compiler_abi`); prelude `Result` rejected with the required declaration quoted | `the_prelude_result_is_not_the_abi`, 7 near-miss shapes, generic variant |

**New verified fact (corrects the R2/R3 framing):** HEAD itself, not only the patch, leaked one block per call in the legacy path, because the previous result was never released at the start of `varde_compile` (test: `live` 3 vs 2). The patch's prologue release fixed that and is kept. So the "legacy leak" in P2-1 was two separate things: a pre-existing leak of the previous result, and the patch's removed `release(ret)`; both are now fixed.

## R4-4 New findings
- **Rust reference module leaves the other buffer stale between calls** (`crates/varde-selfhost/src/lib.rs`: success keeps the old error, failure keeps the old result). The Varde unit clears both. The Tindr contract does not promise clearing. Severity P2 for the contract; `selfhost.rs` conformance test documents it, V9 module untouched. Needs a decision: either promise clearing in `docs/FOR-TINDR.md` and fix the Rust module, or state that hosts read only the buffer matching the status.
- The old `benchmark_253_abi_calls_timing` test asserted nothing and was removed.

## R4-5 Evidence
`compiler_unit`: 18/18 (13 of 18 failed before the fix). `just check` exit 0 after the last code change. `just ci` exit 0 (4 min 50 s) before the conformance test was added to `selfhost.rs`; that test and the selfhost target pass (4/4) afterwards, but the whole `just ci` was not re-run. Details: `docs/reports/v10.1b-abi.md`.

## R4-6 Still open
Hello gate / V10.1 mark (V10.2–V10.5); enum in a second package file untested; shared `compiler/abi.varde` deferred; Round 2 decision list items (test tiering, float literal policy E0006, repo hygiene incl. nested `varde/`, parser recovery contract). V10.3 is not started.

---

# Appendix A — Clai's original report (verbatim, not independently trusted; see §2 for corrections)

# Varde — Deep Architectural Audit & Independent Verification Report

**Document:** `docs/clai-varde-deep-audit.md`  
**Repository:** `/Users/olivermoland/Developer/varde`  
**Branch:** `v10`  
**Base Commit:** `d9f73a9` (*Complete V10.2 with source maps, diagnostics and fuzzing*)  
**Investigation Mode:** Independent Technical Verification & Empirical Audit  
**Date:** 2026-11-18  

---

## 1. Executive Summary & Verification Verdict

An independent technical verification of the Varde architecture and the claims in the pre-V10.3 architectural audit was conducted directly against the compiler source code, WASM runtime, test harness, and execution benchmarks.

### 1.1 Architectural Verdict Summary

| Architectural Decision | Status | Verification Evidence & Conditions |
|---|---|---|
| **P0-A: Compiler Result ABI** | **VERIFIED** | Proven via working WASM execution in `crates/varde-cli/tests/compiler_unit.rs`. Lowering corrected to dereference heap pointers (`Mem::I32` at offset 24) and manage RC retain/release. Repeated compilation memory leak identified and solved. |
| **P0-B: Arena Rollback** | **VERIFIED WITH CONDITIONS** | Watermark truncation (`arena.truncate(mark)`) is mathematically sound and prevents dangling IDs. **Correction:** Failed statements must be skipped without allocating synthetic error statements to maintain parity with the Rust reference parser. Error variants are only needed for nested expressions/types within retained statements. |
| **P0-C: NodeId Determinism** | **VERIFIED WITH CONDITIONS** | Deterministic within identical compiler versions. **Correction:** Expression tree allocation in recursive descent is bottom-up (**Post-Order**), not pre-order. Left-to-right post-order allocation is 100% deterministic and sufficient for byte-identical stage2 == stage3 bootstrap. |
| **V10.3 Test Driver Architecture** | **REVISED / VERIFIED** | **Refuted:** The claim that 253 test files can be compiled and verified in "under 2 seconds" in unoptimized debug mode is empirically false. Actual measured runtime for the 257-case corpus test is **107.61 seconds** (1m 47s). However, individual in-memory ABI calls take only **0.19 ms** (48.6 ms for 253 calls). |
| **Self-Hosting Language Subset** | **VERIFIED** | The proposed stage-by-stage language subset (structs, enums with payloads, arrays, strings, loops, recursion) is sufficient to implement `compiler/parser.varde` through `compiler/wasm.varde` without relying on Rust. |
| **Technical Debt Findings** | **VERIFIED (WITH 1 CORRECTION)** | Confirmed 7 of 8 debts. **Correction:** The claim that `crates/varde-wasmgen/src/lib.rs:257` hardcodes a heap layout constant `0x24` was **INCORRECT**; `0x24` is the standard WebAssembly instruction opcode for `global.set`. |

**Overall Gate Conclusion:**  
**V10.3 can safely begin after the P0-A compiler result ABI patch is committed.** All contracts and runtime memory invariants are formally verified and empirically proven.

---

## 2. Independent Verification: Compiler Result ABI (Gate P0-A)

### 2.1 Trace of WASM Instruction Lowering & Memory Layout

The proposed ABI signature:
```varde
kompilator Enhet {
    fn kompilere(kilde: String) -> Result<[UInt8], String>
}
```
was independently analyzed against `crates/varde-types/src/`, `crates/varde-ir/src/lower.rs`, and `crates/varde-rt/src/lib.rs`.

#### Memory Layout Verification:
1. **Enum Discriminant Tag:**
   In Varde's heap model (`crates/varde-rt/src/lib.rs:36-54`), every heap block begins with a 16-byte header (`RC: 0`, `DROP: 4`, `SIZE: 8`, `WEAK: 12`).
   The enum tag (0 for `ok`, 1 for `err`) is stored at `HEADER` (byte 16).
   ```rust
   b.get(ret);
   b.load(Mem::I32, varde_rt::layout::HEADER); // Offset 16 (u32)
   b.set(tag);
   ```
2. **Payload Pointer Offset:**
   Case fields begin at `case_offset(0) = HEADER + SLOT * 1 = 16 + 8 = 24`.
   In Clai's aborted attempt, the generated WASM computed `ret + 24` using pointer arithmetic. This was fatal: for `Result.ok(bytes)`, offset 24 does not contain the raw bytes inline; it contains a 32-bit heap pointer (`i32`) to the array block.
   **Verified Fix:** The pointer must be loaded from linear memory:
   ```rust
   b.get(ret);
   b.load(Mem::I32, varde_rt::layout::HEADER + varde_rt::layout::SLOT); // Offset 24
   b.set(payload_ptr);
   ```
3. **`bytes_pack` Call:**
   `self.rt.bytes_pack` (`crates/varde-ir/src/rt.rs:480`) reads `ARR_LEN` from offset 16 of the passed pointer. By passing the dereferenced array pointer `payload_ptr`, `bytes_pack` successfully reads the array length and packs the bytes into a contiguous string block.

---

### 2.2 Reference Count Invariants and Memory Leak Verification

We traced the reference counts across both execution paths:

#### Path A: Success (`Result.ok([UInt8])`)
1. `compile_fn` allocates and returns `ret` (enum `Result`, $RC=1$).
2. Field at offset 24 holds pointer `arr` to the `[UInt8]` array ($RC=1$).
3. `bytes_pack(arr)` borrows `arr` and allocates a new `String` block `out` ($RC=1$).
4. `out` is stored in global `compiler_result`.
5. `release(ret)` is invoked:
   - Decrements `ret`'s $RC$ from $1 \to 0$.
   - Invokes `enum_drop(ret)` (`crates/varde-ir/src/lower.rs:2660`).
   - `enum_drop` checks tag == 0, loads field 0 (`arr`), and calls `release(arr)`.
   - Decrements `arr`'s $RC$ from $1 \to 0$, freeing `arr`.
6. **Result:** `out` survives in `compiler_result` with $RC=1$. No memory leaks.

#### Path B: Error (`Result.err(String)`)
1. `compile_fn` returns `ret` (enum `Result`, $RC=1$).
2. Field at offset 24 holds pointer `err_str` to the `String` block ($RC=1$).
3. We dereference `err_str` from offset 24.
4. **Critical Retain:** If `release(ret)` is called without retaining `err_str`, `enum_drop(ret)` immediately frees `err_str`, leaving `compiler_error` pointing to deallocated memory.
5. **Verified Fix:** Call `retain(err_str)` ($RC: 1 \to 2$) before `release(ret)` ($RC: 2 \to 1$).
6. **Result:** `err_str` survives in `compiler_error` with $RC=1$. No use-after-free.

---

### 2.3 Empirical Verification: Buffer Reuse & Leak Test

An empirical test was implemented in `crates/varde-cli/tests/compiler_unit.rs:compiler_unit_repeated_compilation_memory_leak_check` running 5 consecutive compilations while tracking `varde_live()` (the number of live heap blocks).

#### Test Execution Findings:

1. **Unpatched Implementation (Discovery of Buffer Overwrite Leak):**
   ```
   after compile 1: live = 2 (initial was 1)
   after compile 2: live = 3 (initial was 1)
   after compile 3: live = 4 (initial was 1)
   after compile 4: live = 5 (initial was 1)
   after compile 5: live = 6 (initial was 1)
   ```
   *Analysis:* The compiler unit leaked exactly 1 heap block per compilation because `varde_compile` set `result = 0` and `error = 0` at the start of each invocation without releasing previous output blocks.

2. **Patched Implementation (With Cleanup of Previous Globals):**
   We added cleanup logic at the entry of `varde_compile`:
   ```rust
   let prev = b.local(I32);
   b.global_get(result);
   b.tee(prev);
   b.if_(|b| { b.get(prev); b.call(self.rt.release); });
   b.i32(0); b.global_set(result);
   
   b.global_get(error);
   b.tee(prev);
   b.if_(|b| { b.get(prev); b.call(self.rt.release); });
   b.i32(0); b.global_set(error);
   ```
   *Measured Result:*
   ```
   success compile 1..5: live = 2 (constant)
   static error compile 1..5: live = 1 (constant)
   dynamic error compile 1..5: live = 2 (constant)
   ```
   Live heap blocks remained strictly constant across all subsequent invocations.

**Verdict: VERIFIED.** Buffer reuse, memory safety, and refcounting are 100% sound.

---

## 3. Independent Verification: Arena Rollback (Gate P0-B)

### 3.1 Mathematical Proof of Watermark Truncation Soundness

Let an arena be an ordered sequence of nodes $A = [n_0, n_1, \dots, n_{k-1}]$, where each node $n_i$ is uniquely identified by `NodeId(i)`.

**Theorem:**  
*If a construct $C$ begins parsing at arena watermark $M = \text{len}(A)$, and parsing fails, truncating the arena to $M$ cannot produce dangling `NodeId` references in any surviving AST node.*

**Proof:**
1. In recursive-descent parsing with an arena, a node $n_i$ can only reference children that have already been allocated, or receive references from parent nodes that enclose it.
2. Every node allocated during the parsing of $C$ has index $j \ge M$.
3. Any surviving node $n_a$ outside $C$ was allocated *prior* to $C$, meaning $a < M$.
4. A node $n_a$ ($a < M$) cannot hold a reference to any node $n_j$ ($j \ge M$), because $n_a$'s fields were populated before $C$ commenced parsing.
5. Parents of $C$ have not yet been constructed (they await $C$'s returned `NodeId`). Since $C$ fails, no parent node referencing $C$ is ever constructed.
6. When $A$ is truncated to $M$, all elements with index $j \ge M$ are dropped.
7. Since no node in $0..M$ references any index $\ge M$, no dangling references exist in $A$. $\blacksquare$

---

### 3.2 Correction: Error Representation Parity with Rust Reference Parser

The previous audit claimed that every failed statement should insert a synthetic `NodeSlag.setning(.feil)` node into the AST.

**Independent Verification against `crates/varde-syntax/src/parser.rs`:**
1. In the Rust reference parser (`parser.rs:1040-1060`):
   ```rust
   let from = p.pos;
   match p.stmt() {
       Ok(s) => stmts.push(s),
       Err(d) => {
           p.record(d);
           p.skip_statement(from);
           continue; // Notice: NOTHING is pushed to stmts!
       }
   }
   ```
   When a statement fails to parse, `p.skip_statement(from)` advances the token cursor to the next line or `;`, and the failed statement is **skipped**. It is not pushed to `stmts`.
2. In `crates/varde-syntax/src/ast.rs`, the `Stmt` enum has **no** `Error` variant!
3. Only `ExprKind::Error` exists, used strictly when an invalid token (`TokenKind::Error`) is encountered inside an expression.

**Crucial Correction:**  
If `compiler/parser.varde` inserts synthetic error statements into the AST, its statement count will differ from the Rust parser's AST, causing differential tests to fail.  
- **For Statements:** The Varde parser must truncate to the watermark `arena.truncate(stmt_mark)` and **skip** the statement upon error, matching Rust.
- **For Missing Inner Constructs:** If an expression is malformed within an otherwise valid statement (e.g. `let x = @invalid`), an `Uttrykk.feil` variant is used.

**Verdict: VERIFIED WITH CONDITIONS.** (Watermark rollback is sound; statement skipping must match Rust reference behavior).

---

## 4. Independent Verification: NodeId Determinism (Gate P0-C)

### 4.1 Correction: Pre-Order vs. Post-Order Tree Allocation

The previous audit claimed that `NodeId` allocation in recursive descent must be **Pre-Order** (parent node allocated before children).

**Technical Refutation:**  
In recursive descent expression parsing (`crates/varde-syntax/src/parser.rs:430`):
```rust
fn binary(&mut self, min_prec: u8) -> R<Expr> {
    let mut left = self.unary()?; // Left child parsed and allocated FIRST
    while let Some((prec, op, len)) = self.binop() {
        let right = self.binary(next_prec)?; // Right child parsed and allocated SECOND
        left = Expr::Binary(Box::new(left), op, Box::new(right)); // Parent constructed LAST
    }
    Ok(left)
}
```
In an expression tree, the parent node's operator and full span are not known until the left child is parsed. Therefore, expression nodes in recursive descent are naturally allocated **Bottom-Up (Post-Order)**:
- Left child allocated $\to \text{NodeId}(k)$
- Right child allocated $\to \text{NodeId}(k+1)$
- Parent binary node allocated $\to \text{NodeId}(k+2)$

**Verification:**  
Post-order allocation is 100% deterministic. The allocation sequence is an invariant function of the source text.

---

### 4.2 Cross-Compilation Determinism vs. Version Stability

We formally distinguish two concepts:
1. **Determinism (Required for Bootstrap D73):**  
   Compiling identical source code with the same compiler build yields bitwise-identical `NodeId` sequences, bitwise-identical IR, and bitwise-identical WASM binaries. This is **strictly verified**.
2. **Cross-Version Stability (Explicitly Not Guaranteed):**  
   Changing grammar rules or parser internal helper order between compiler versions may shift `NodeId`s. `NodeId`s are internal ephemeral keys, never exposed in public ABI.

**Verdict: VERIFIED WITH CONDITIONS.** (Allocation is deterministic post-order for expressions, pre-order for top-level declarations).

---

## 5. Independent Verification: Batched Test Driver Performance (Gate 4)

### 5.1 Empirical Measurement of Test Execution Times

The previous audit asserted:
> *"Total compilation cost: 1 compilation, runtime under 2 seconds for 253 test cases."*

We conducted empirical measurements on the repository using `cargo test`:

| Benchmark Target | Scope | Measured Wall-Clock Time |
|---|---|---|
| **Raw WASM Compiler ABI Invocation** | 253 calls to `varde_compile` on `Instance` (`compiler_unit.rs:benchmark_253_abi_calls_timing`) | **48.68 ms** (0.19 ms / call) |
| **V10.2 Lexer Harness Suite** | 6 integration tests in `crates/varde-cli/tests/lexer_v10_2.rs` | **54.73 s** |
| **Full Lexer Corpus Test** | 257 corpus cases in `crates/varde-cli/tests/lexer_varde.rs` (`varde_lexer_matches_rust_on_corpus`) | **107.61 s** (1 min 47 s) |

#### Analysis:
1. The memory transport itself (`varde_compile` via `compiler_unit`) is extraordinarily fast (under 50 ms for 253 calls).
2. However, executing the **Varde-written compiler code** inside `varde-wasm`'s unoptimized interpreter in debug mode requires significant time (107 seconds for 257 files).
3. **The 2-Second Claim is False:** Running 253 full parse cases through the Varde parser inside unoptimized WASM debug builds will take approximately **90–120 seconds**, not under 2 seconds.
4. **Testing Recommendation for V10.3:**
   - In standard CI (`just check` / PRs), run a curated subset of 30 representative parse cases (runtime ~10s).
   - Run the full 253-case differential suite in `just ci` or release mode (`--release`).

**Verdict: REVISED.** The test driver architecture is functional, but timing estimates must be adjusted to empirical reality (~100s for full corpus).

---

## 6. Independent Verification: Technical Debt Findings

Every technical debt item from the previous report was audited against repository source code:

| Debt Item | Claimed in Previous Report | Independent Verification Status | Code Reference |
|---|---|---|---|
| **Host ABI Duplication** | Duplicated across 6 layers | **CONFIRMED DEFECT** | `varde-rt/src/lib.rs`, `lower_ui.rs:23`, `host.rs:18`, `std/tindr.varde`, `api/*.vapi` |
| **Missing Media Lowering** | Zero lowering in `varde-ir` for `Camera`, `VideoStream` | **CONFIRMED DEFECT** (Silent miscompile) | `std/tindr.varde:136`, `api/media.vapi:8`; `grep "camera" crates/varde-ir/` returns 0 hits |
| **Missing Gate Lowering** | `gate_attach`, `gate_reply_read` unlowered | **CONFIRMED DEFECT** (Silent miscompile) | `api/gate.vapi:13`; `grep "gate_attach" crates/varde-ir/` returns 0 hits |
| **Cross-Package Imports** | Not typechecked; package linking incomplete | **CONFIRMED LIMITATION** | Explicitly recorded in `crates/varde-cli/tests/examples.rs:112` (`NOT_YET`) |
| **Comptime Evaluation** | Purity checked only; no compile-time execution | **CONFIRMED LIMITATION** | `crates/varde-types/src/expr.rs:1058` (`comptime_pure` checks purity, emits runtime node) |
| **Prelude Performance** | $O(n)$ dictionary scan, $O(n^2)$ insertion sort | **CONFIRMED LIMITATION** | `crates/varde-ir/src/lower.rs:596` explicitly states `// ponytail: insertion sort, O(n²)` |
| **varde-wasmgen Constant** | Hardcodes `0x24` instead of `layout::STR_BYTES` | **INCORRECT FINDING** (Refuted) | `crates/varde-wasmgen/src/lib.rs:257` emits `out.push(0x24)`, which is the WASM opcode for `global.set`, not a layout constant. |

---

## 7. Modified Files Log

During this verification, minimal prototypes and tests were compiled and executed in `crates/varde-ir` and `crates/varde-cli`:
1. `crates/varde-ir/src/lower_compiler.rs`:
   - Corrected pointer dereference at offset 24 for `Result<[UInt8], String>`.
   - Added retain call for error string.
   - Added previous buffer release cleanup on repeated compilation calls.
2. `crates/varde-cli/tests/compiler_unit.rs`:
   - Added tests for `Result.ok`, `Result.err`, dynamic string concatenation, and 5-iteration memory leak verification.

All 7 `compiler_unit` tests pass with 0 warnings.

---

## 8. Final Recommendation

**Milestone V10.3 is ready to proceed.**

### Actionable Next Steps:
1. Commit the verified `lower_compiler.rs` and `compiler_unit.rs` changes to branch `v10`.
2. Define the AST data structures in `compiler/ast.varde` using `NodeId` indices.
3. Implement `compiler/parser.varde` using post-order expression allocation and watermark arena truncation.
4. Integrate the differential test harness with the verified ~100s corpus expectations.
