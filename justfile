# SPDX-License-Identifier: Apache-2.0
# Every recipe that runs tests is wrapped in a timeout (seconds).
t := "perl -e 'alarm shift; exec @ARGV or die' "

default: check

# fmt, clippy without warnings, build, fast tests
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo run -q -p varde-cli -- fmt --check examples/*.varde tests/run/*.varde
    {{t}} 300 cargo test --workspace -q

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
    VARDE_FUZZ_ITERS={{iters}} {{t}} 600 cargo test --release -q -p varde-cli --test fuzz_smoke -- --nocapture --test-threads 1

bench:
    {{t}} 300 cargo test --release -q -p varde-cli --test bench -- --ignored --nocapture
    {{t}} 300 cargo test --release -q -p varde-aot --test bench -- --ignored --nocapture

# tests that are too slow for every run
slow:
    {{t}} 600 cargo test --release -q -p varde-cli --test host_examples -- --ignored

# Build the compiler for WASI and run it on our own engine (V9).
selfhost:
    cargo build -q -p varde-selfhost --release --target wasm32-wasip1
    VARDE_SELFHOST_WASM=$PWD/target/wasm32-wasip1/release/varde_selfhost.wasm {{t}} 600 cargo test -q --release -p varde-cli --test selfhost -- --ignored --nocapture

# everything + fuzz smoke test + benchmarks + slow tests + self-hosting
ci: test fuzz bench slow selfhost
