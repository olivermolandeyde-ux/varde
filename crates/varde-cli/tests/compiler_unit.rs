// SPDX-License-Identifier: Apache-2.0
//! V10.1: a `kompilator` unit exposes the same memory ABI as V9.
//!
//! The fixture below is deliberately an identity function, not a compiler:
//! this tests the transport, ownership and validation around a Varde
//! function. Compiler logic belongs to V10.2 and later.

use varde_wasm::{Host, Instance, Memory, Trap, Value};

const ECHO: &str = "kompilator Ekko {
    fn kompilere(kilde: String) -> [UInt8] {
        kilde.bytes
    }
}
";

struct NoHost;

impl Host for NoHost {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        _args: &[Value],
        _memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        Err(Trap::Host(format!("unexpected import {module}.{name}")))
    }
}

fn load(src: &str) -> Instance<'static> {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    Instance::from_owned(wasm, u64::MAX).expect("the compiler module loads")
}

fn i32_call(instance: &mut Instance<'static>, host: &mut NoHost, name: &str) -> i32 {
    instance
        .invoke(host, name, &[])
        .unwrap_or_else(|trap| panic!("{name}: {trap}"))[0]
        .as_i32()
        .unwrap_or_else(|| panic!("{name} has no i32 result"))
}

fn bytes(instance: &Instance<'static>, ptr: i32, len: i32) -> Vec<u8> {
    if len == 0 {
        return Vec::new();
    }
    instance
        .memory()
        .read(ptr as usize, len as usize)
        .expect("the ABI pointer is inside memory")
        .to_vec()
}

#[test]
fn transports_source_and_result_through_the_v9_abi() {
    let mut instance = load(ECHO);
    let mut host = NoHost;
    let capacity = i32_call(&mut instance, &mut host, "varde_input_capacity");
    assert_eq!(capacity, 4 << 20);
    let input = i32_call(&mut instance, &mut host, "varde_input_ptr");
    let src = "hei æøå";
    instance
        .memory_mut()
        .write(input as usize, src.as_bytes())
        .expect("source fits");
    let status = instance
        .invoke(&mut host, "varde_compile", &[Value::i32(src.len() as i32)])
        .expect("compile runs")[0]
        .as_i32()
        .expect("a status");
    assert_eq!(status, 0);
    let ptr = i32_call(&mut instance, &mut host, "varde_result_ptr");
    let len = i32_call(&mut instance, &mut host, "varde_result_len");
    assert_eq!(bytes(&instance, ptr, len), src.as_bytes());
}

#[test]
fn refuses_non_utf8_source_and_keeps_the_error_in_the_abi() {
    let mut instance = load(ECHO);
    let mut host = NoHost;
    let input = i32_call(&mut instance, &mut host, "varde_input_ptr");
    instance
        .memory_mut()
        .write(input as usize, &[0xff, 0xfe])
        .expect("two bytes fit");
    let status = instance
        .invoke(&mut host, "varde_compile", &[Value::i32(2)])
        .expect("compile runs")[0]
        .as_i32()
        .expect("a status");
    assert_eq!(status, 2);
    let ptr = i32_call(&mut instance, &mut host, "varde_error_ptr");
    let len = i32_call(&mut instance, &mut host, "varde_error_len");
    let error = String::from_utf8(bytes(&instance, ptr, len)).expect("UTF-8 diagnostic");
    assert!(error.contains("UTF-8"), "{error}");
}

#[test]
fn refuses_source_larger_than_the_input_buffer() {
    let mut instance = load(ECHO);
    let mut host = NoHost;
    let capacity = i32_call(&mut instance, &mut host, "varde_input_capacity");
    let status = instance
        .invoke(
            &mut host,
            "varde_compile",
            &[Value::i32(capacity.wrapping_add(1))],
        )
        .expect("the guard runs before reading")[0]
        .as_i32()
        .expect("a status");
    assert_eq!(status, 2);
}

#[test]
fn a_compiler_unit_needs_the_required_function() {
    let src = "kompilator Tom {\n}\n";
    let errors = varde_cli::compile(src).expect_err("the unit is incomplete");
    assert!(
        errors[0].message.contains("kompilere"),
        "{}",
        errors[0].message
    );
}
