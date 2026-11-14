// SPDX-License-Identifier: Apache-2.0
//! The mock host must enforce the contract, not just the compiler.

fn hello() -> Vec<u8> {
    varde_cli::compile("fn main() { print(\"hei\") }").unwrap()
}

/// Replaces the one occurrence of `from` in `wasm` with `to`.
fn patch(mut wasm: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    let hits: Vec<usize> = (0..wasm.len() - from.len())
        .filter(|&i| wasm[i..].starts_with(from))
        .collect();
    assert_eq!(hits.len(), 1, "pattern must be unique");
    wasm[hits[0]..hits[0] + to.len()].copy_from_slice(to);
    wasm
}

#[test]
fn unknown_handle_traps() {
    // `i32.const 1; i32.const 16; i32.const 3; call 0` with handle 1 -> 2.
    let wasm = patch(hello(), &[0x41, 1, 0x41, 16, 0x41, 3, 0x10, 0], &[0x41, 2]);
    let err = varde_host_mock::run(&wasm).unwrap_err();
    assert!(err.contains("handle 2 is not a log handle"), "{err}");
}

#[test]
fn text_outside_memory_traps() {
    // Same call with pointer 16 -> -1 (0x7f in signed LEB128).
    let wasm = patch(
        hello(),
        &[0x41, 1, 0x41, 16, 0x41, 3, 0x10, 0],
        &[0x41, 1, 0x41, 0x7f],
    );
    let err = varde_host_mock::run(&wasm).unwrap_err();
    assert!(err.contains("outside memory"), "{err}");
}

#[test]
fn huge_length_traps_without_allocating() {
    // Length 3 -> -1, which the host must read as 4 GiB and refuse.
    let wasm = patch(
        hello(),
        &[0x41, 16, 0x41, 3, 0x10, 0],
        &[0x41, 16, 0x41, 0x7f],
    );
    let err = varde_host_mock::run(&wasm).unwrap_err();
    assert!(err.contains("outside memory"), "{err}");
}

#[test]
fn garbage_is_rejected_not_run() {
    assert!(
        varde_host_mock::run(b"not wasm")
            .unwrap_err()
            .contains("invalid module")
    );
}

#[test]
fn endless_recursion_is_stopped() {
    let wasm = varde_cli::compile("fn main() { main() }").unwrap();
    assert!(varde_host_mock::run(&wasm).unwrap_err().contains("trap"));
}
