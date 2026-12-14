# SPDX-License-Identifier: LicenseRef-VTL-1.0
# Every recipe that runs tests is wrapped in a timeout (seconds). The limits
# were measured on an ARM laptop; a slower host (the x86-64 cloud container is
# about 3 times slower) sets VARDE_TIME_SCALE=4. The limits are scaled, never
# removed (D134).
t := "perl -e 'alarm shift; exec @ARGV or die' "
scale := env_var_or_default("VARDE_TIME_SCALE", "1")

default: check

# fmt, clippy without warnings, build, fast tests
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo run -q -p varde-cli -- fmt --check examples/*.varde tests/run/*.varde
    {{t}} $(({{scale}} * 300)) cargo test --workspace -q

# everything: all tests plus the bare-metal builds
test: check nostd

# crates that go into Tindr must build without std for both targets
nostd:
    cargo build -q -p varde-rt --target x86_64-unknown-none
    cargo build -q -p varde-rt --target aarch64-unknown-none
    cargo build -q -p varde-wasm --target x86_64-unknown-none
    cargo build -q -p varde-wasm --target aarch64-unknown-none
    cargo build -q -p varde-aot --target x86_64-unknown-none
    cargo build -q -p varde-aot --target aarch64-unknown-none

# short fuzz run in release mode
fuzz iters="300000":
    VARDE_FUZZ_ITERS={{iters}} {{t}} $(({{scale}} * 600)) cargo test --release -q -p varde-cli --test fuzz_smoke -- --nocapture --test-threads 1

bench:
    {{t}} $(({{scale}} * 300)) cargo test --release -q -p varde-cli --test bench -- --ignored --nocapture
    {{t}} $(({{scale}} * 300)) cargo test --release -q -p varde-aot --test bench -- --ignored --nocapture

# tests that are too slow for every run
slow:
    {{t}} $(({{scale}} * 600)) cargo test --release -q -p varde-cli --test host_examples -- --ignored

# V10.3 parser and number tests too large for `just check` (plan v10.3 §13).
parser-slow:
    {{t}} $(({{scale}} * 1200)) cargo test -q -p varde-cli --test numbers_varde -- --ignored
    {{t}} $(({{scale}} * 600)) cargo test -q -p varde-cli --test parser_expr_varde -- --ignored
    {{t}} $(({{scale}} * 900)) cargo test -q -p varde-cli --test parser_core_varde -- --ignored
    {{t}} $(({{scale}} * 1800)) cargo test -q -p varde-cli --test parse_source_varde -- --ignored

# V10.4 checker tests too large for `just check` (plan v10.4 §9): the
# compiler checking itself and the whole determinism sample.
types-slow:
    {{t}} $(({{scale}} * 900)) cargo test -q -p varde-cli --test types_varde -- --ignored --nocapture

# V10.5.1 IR encoder tests too large for `just check` (plan v10.5 §7): 2 000
# random modules and the whole corpus through the Varde encoder.
ir-slow:
    {{t}} $(({{scale}} * 900)) cargo test -q -p varde-cli --test ir_varde -- --ignored --nocapture

# V10.5.8 backend tests too large for `just check` (plan v10.5 §9): the whole
# corpus, the compiler compiling itself, differential fuzz, bombs and the
# stack budget, all against Rust.
backend-slow:
    {{t}} $(({{scale}} * 3600)) cargo test -q -p varde-cli --test backend_full_varde -- --ignored --nocapture --test-threads 1
    {{t}} $(({{scale}} * 3600)) cargo test -q -p varde-cli --test units_varde -- --ignored --nocapture --test-threads 1
    {{t}} $(({{scale}} * 600)) cargo test -q -p varde-cli --test varde_modules_run -- --ignored --nocapture --test-threads 1
    {{t}} $(({{scale}} * 1800)) cargo test -q -p varde-cli --test backend_varde -- --ignored --nocapture --test-threads 1

# V11-ytelse: AOT-compiled kernels and whole Varde programs against equal Rust, timed natively (x86-64 only).
perf:
    {{t}} $(({{scale}} * 300)) cargo test --release -q -p varde-aot --test perf_x86 -- --ignored --nocapture
    {{t}} $(({{scale}} * 600)) cargo test --release -q -p varde-aot --test perf_varde -- --ignored --nocapture

# V11-ytelse: instructions per run of each benchmark (valgrind), against docs/reports/perf-instr.txt; --update rewrites it.
perf-count:
    scripts/perf_count.sh

# V10.7: stage1 (built by Rust) builds stage2, stage2 builds stage3, and all three
# are the same bytes (D140), then stage3 compiles the corpus like Rust. Nothing after stage1 calls the Rust compiler.
# By hand: `cargo run -q -p varde-cli --bin varde -- bootstrap -o target/bootstrap`.
bootstrap:
    {{t}} $(({{scale}} * 3600)) cargo test -q -p varde-cli --test bootstrap_chain -- --ignored --exact the_bootstrap_chain --nocapture

# Build the compiler for WASI and run it on our own engine (V9).
selfhost:
    cargo build -q -p varde-selfhost --release --target wasm32-wasip1
    VARDE_SELFHOST_WASM=$PWD/target/wasm32-wasip1/release/varde_selfhost.wasm {{t}} $(({{scale}} * 600)) cargo test -q --release -p varde-cli --test selfhost -- --ignored --nocapture

# The generated x86-64 code decoded by LLVM (needs clang and llvm-objdump). Not
# native execution; see x86-native for that.
x86-static:
    {{t}} $(({{scale}} * 300)) cargo test -q -p varde-aot --test x86_disasm -- --ignored --nocapture

# Runs the generated x86-64 code on the CPU. Only meaningful on an x86-64 host:
# elsewhere the tests are reported as ignored, never as passed (D85).
x86-native:
    @if [ "$(uname -m)" != "x86_64" ]; then echo "x86-native: this host is $(uname -m), not x86-64. The native tests are IGNORED; nothing ran natively."; fi
    {{t}} $(({{scale}} * 300)) cargo test -p varde-aot --test native_x86 -- --nocapture

# The ARM64 backend's tests on an x86-64 host, under qemu user-mode emulation
# (needs qemu-user, gcc-aarch64-linux-gnu and the aarch64-unknown-linux-gnu std).
# Checks behaviour only; the timings of an emulator say nothing about ARM64.
arm64-qemu:
    CARGO_TARGET_DIR=target/arm64-qemu CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUNNER="qemu-aarch64 -L /usr/aarch64-linux-gnu" {{t}} $(({{scale}} * 900)) cargo test -q --release --target aarch64-unknown-linux-gnu -p varde-aot

# everything + fuzz smoke test + benchmarks + slow tests + self-hosting
ci: test fuzz bench slow parser-slow types-slow ir-slow backend-slow bootstrap selfhost x86-static
