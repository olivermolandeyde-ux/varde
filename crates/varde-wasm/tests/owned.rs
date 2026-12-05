// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V8 hardening: an instance can own its module bytes, so a host does not
//! have to leak a copy to outlive the call that passed them in.

use varde_wasm::{Instance, NoHost};

#[test]
fn module_bytes_outlive_the_source_vector() {
    let wasm = varde_cli::compile("fn main() { let x = 1 + 2 }").expect("compiles");
    let len = wasm.len();
    let mut instance = Instance::from_owned(wasm, 1_000_000).expect("loads");
    assert!(instance.owns_bytes());
    assert_eq!(instance.module_bytes().len(), len);
    // The original `Vec` is gone; decoding, validation and execution still
    // read the bytes that the instance keeps.
    instance
        .invoke(&mut NoHost, "main", &[])
        .expect("runs from the owned bytes");
    // The module also carries the runtime helpers, so just check that the
    // function index space was built from the owned bytes.
    assert!(instance.func_count() >= 1);
}

#[test]
fn a_borrowed_instance_still_works() {
    let wasm = varde_cli::compile("fn main() { let x = 1 + 2 }").expect("compiles");
    let mut instance = Instance::load(&wasm, 1_000_000).expect("loads");
    assert!(!instance.owns_bytes());
    assert_eq!(instance.module_bytes(), wasm.as_slice());
    instance
        .invoke(&mut NoHost, "main", &[])
        .expect("runs from the borrowed bytes");
}
