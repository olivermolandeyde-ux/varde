// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V6 task 6: every runtime failure is a trap, never a panic, and each
//! reason is the one the specification names.

mod common;

use common::{I32, Mod, sleb};
use varde_wasm::{Instance, NoHost, Trap};

const FUEL: u64 = 1_000_000;

fn trap(m: &Mod) -> Trap {
    let bytes = m.build();
    let mut instance = Instance::load(&bytes, FUEL).expect("loads and validates");
    instance
        .invoke(&mut NoHost, "main", &[])
        .expect_err("should trap")
}

fn empty(m: &mut Mod) -> u32 {
    m.ty(&[], &[])
}

#[test]
fn a_load_outside_memory_traps() {
    let mut m = Mod::new();
    m.memory();
    let t = empty(&mut m);
    let mut body = vec![0x41];
    sleb(65_535, &mut body); // the last byte of the page
    body.extend_from_slice(&[0x28, 0x02, 0x00, 0x1a]); // i32.load; drop
    m.func(t, &body);
    assert_eq!(trap(&m), Trap::OutOfBounds);
}

#[test]
fn division_by_zero_and_min_by_minus_one_trap() {
    let mut m = Mod::new();
    let t = empty(&mut m);
    m.func(t, &[0x41, 0x01, 0x41, 0x00, 0x6d, 0x1a]);
    assert_eq!(trap(&m), Trap::DivideByZero);

    let mut m = Mod::new();
    let t = empty(&mut m);
    let mut body = vec![0x41];
    sleb(i64::from(i32::MIN), &mut body);
    body.extend_from_slice(&[0x41, 0x7f, 0x6d, 0x1a]);
    m.func(t, &body);
    assert_eq!(trap(&m), Trap::IntegerOverflow);
}

#[test]
fn unreachable_is_a_trap() {
    let mut m = Mod::new();
    let t = empty(&mut m);
    m.func(t, &[0x00]);
    assert_eq!(trap(&m), Trap::Unreachable);
}

#[test]
fn an_indirect_call_of_the_wrong_type_traps() {
    let mut m = Mod::new();
    let target = m.ty(&[I32], &[I32]);
    let call_site = m.ty(&[], &[]);
    // Function 0 is `main` with the call site's type; function 1 is the
    // target with another type, and sits in the table.
    m.func(call_site, &[0x41, 0x00, 0x11, 0x01, 0x00]);
    m.func(target, &[0x20, 0x00]);
    m.table(&[1]);
    assert_eq!(trap(&m), Trap::IndirectTypeMismatch);
}

#[test]
fn endless_recursion_stops_at_the_call_stack_limit() {
    let mut m = Mod::new();
    let t = empty(&mut m);
    m.func(t, &[0x10, 0x00]);
    assert_eq!(trap(&m), Trap::CallStackExhausted);
}

#[test]
fn table_errors_trap() {
    // A null element.
    let mut m = Mod::new();
    let t = empty(&mut m);
    m.func(t, &[0x41, 0x00, 0x11, 0x00, 0x00]);
    m.bare_table(1);
    assert_eq!(trap(&m), Trap::UninitializedElement);

    // An index past the table.
    let mut m = Mod::new();
    let t = empty(&mut m);
    m.func(t, &[0x41, 0x01, 0x11, 0x00, 0x00]);
    m.bare_table(1);
    assert_eq!(trap(&m), Trap::InvalidTableIndex);
}
