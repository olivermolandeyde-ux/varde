// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1b: a `kompilator` unit exposes the V9 memory ABI around a dedicated
//! `Kompileringsresultat` enum (decision D78).
//!
//! The fixtures are deliberately identity-like functions, not compilers: this
//! tests the transport, ownership and validation around a Varde function.
//! The enum is declared inline in every fixture; there is no shared ABI file
//! yet. The legacy `-> [UInt8]` signature stays accepted until V10.5.

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// The required declaration, quoted by the diagnostics.
const ENUM: &str = "enum Kompileringsresultat {
    ok([UInt8])
    feil(String)
}
";

const LEGACY: &str = "kompilator Ekko {
    fn kompilere(kilde: String) -> [UInt8] {
        kilde.bytes
    }
}
";

/// Echoes the source as module bytes, except that the source `feil`
/// produces an error and `dyn` a freshly built (heap) error text.
fn unit(decl: &str) -> String {
    format!(
        "{decl}
kompilator Ekko {{
    fn kompilere(kilde: String) -> Kompileringsresultat {{
        if kilde == \"feil\" {{
            return Kompileringsresultat.feil(\"compiler error: invalid syntax\")
        }}
        if kilde == \"dyn\" {{
            return Kompileringsresultat.feil(\"dynamic error: \" + kilde)
        }}
        return Kompileringsresultat.ok(kilde.bytes)
    }}
}}
"
    )
}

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

/// One loaded compiler unit plus the helpers to drive its ABI.
struct Unit {
    instance: Instance<'static>,
    host: NoHost,
}

struct Outcome {
    status: i32,
    result: Vec<u8>,
    error: Vec<u8>,
}

impl Unit {
    fn new(src: &str) -> Unit {
        let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
        Unit {
            instance: Instance::from_owned(wasm, u64::MAX).expect("the compiler module loads"),
            host: NoHost,
        }
    }

    fn i32(&mut self, name: &str) -> i32 {
        self.instance
            .invoke(&mut self.host, name, &[])
            .unwrap_or_else(|trap| panic!("{name}: {trap}"))[0]
            .as_i32()
            .unwrap_or_else(|| panic!("{name} has no i32 result"))
    }

    fn read(&mut self, what: &str) -> Vec<u8> {
        let ptr = self.i32(&format!("varde_{what}_ptr"));
        let len = self.i32(&format!("varde_{what}_len"));
        if len == 0 {
            return Vec::new();
        }
        self.instance
            .memory()
            .read(ptr as usize, len as usize)
            .expect("the ABI pointer is inside memory")
            .to_vec()
    }

    fn compile_bytes(&mut self, src: &[u8]) -> Outcome {
        let input = self.i32("varde_input_ptr");
        self.instance
            .memory_mut()
            .write(input as usize, src)
            .expect("source fits");
        self.compile_len(src.len() as i32)
    }

    fn compile_len(&mut self, len: i32) -> Outcome {
        let status = self
            .instance
            .invoke(&mut self.host, "varde_compile", &[Value::i32(len)])
            .expect("compile runs")[0]
            .as_i32()
            .expect("a status");
        Outcome {
            status,
            result: self.read("result"),
            error: self.read("error"),
        }
    }

    fn compile(&mut self, src: &str) -> Outcome {
        self.compile_bytes(src.as_bytes())
    }

    fn live(&mut self) -> i32 {
        self.i32("varde_live")
    }
}

fn rejected(src: &str) -> String {
    let errors = varde_cli::compile(src).expect_err("the unit must be rejected");
    errors
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- the dedicated enum: both outcomes -------------------------------

#[test]
fn ok_case_publishes_the_module_bytes_with_status_0() {
    let mut u = Unit::new(&unit(ENUM));
    assert_eq!(u.i32("varde_input_capacity"), 4 << 20);
    let o = u.compile("hei æøå");
    assert_eq!(o.status, 0);
    assert_eq!(o.result, "hei æøå".as_bytes());
    assert!(o.error.is_empty(), "no diagnostic on success");
}

#[test]
fn feil_case_publishes_the_diagnostic_with_status_1() {
    let mut u = Unit::new(&unit(ENUM));
    let o = u.compile("feil");
    assert_eq!(o.status, 1);
    assert_eq!(o.error, b"compiler error: invalid syntax");
    assert!(o.result.is_empty(), "no module bytes on error");
}

#[test]
fn feil_case_keeps_a_heap_allocated_diagnostic_alive() {
    let mut u = Unit::new(&unit(ENUM));
    let o = u.compile("dyn");
    assert_eq!(o.status, 1);
    assert_eq!(o.error, b"dynamic error: dyn");
}

#[test]
fn the_case_is_found_by_declaration_not_by_position() {
    // `feil` first: tag 0 now means error, the ABI must not assume `ok` = 0.
    let swapped = "enum Kompileringsresultat {
    feil(String)
    ok([UInt8])
}
";
    let mut u = Unit::new(&unit(swapped));
    let ok = u.compile("abc");
    assert_eq!((ok.status, ok.result.as_slice()), (0, &b"abc"[..]));
    assert!(ok.error.is_empty());
    let err = u.compile("feil");
    assert_eq!(err.status, 1);
    assert_eq!(err.error, b"compiler error: invalid syntax");
    assert!(err.result.is_empty());
}

#[test]
fn alternating_outcomes_on_one_instance_do_not_leak() {
    let mut u = Unit::new(&unit(ENUM));
    // Warm-up: the first calls allocate the input buffer.
    u.compile("abc");
    let ok_live = u.live();
    u.compile("feil");
    let err_live = u.live();
    u.compile("dyn");
    let dyn_live = u.live();
    for round in 0..5 {
        let o = u.compile("abc");
        assert_eq!(o.status, 0);
        assert!(o.error.is_empty(), "round {round}: stale error after ok");
        assert_eq!(u.live(), ok_live, "round {round}: ok leaks");
        let o = u.compile("feil");
        assert_eq!(o.status, 1);
        assert!(
            o.result.is_empty(),
            "round {round}: stale result after error"
        );
        assert_eq!(u.live(), err_live, "round {round}: error leaks");
        let o = u.compile("dyn");
        assert_eq!(o.status, 1);
        assert_eq!(u.live(), dyn_live, "round {round}: heap error leaks");
    }
}

// ---- status 2 stays host-side ---------------------------------------

#[test]
fn non_utf8_source_is_status_2_with_the_enum_unit() {
    let mut u = Unit::new(&unit(ENUM));
    let o = u.compile_bytes(&[0xff, 0xfe]);
    assert_eq!(o.status, 2);
    assert!(
        String::from_utf8(o.error)
            .expect("UTF-8 diagnostic")
            .contains("UTF-8")
    );
    assert!(o.result.is_empty());
}

#[test]
fn oversized_source_is_status_2_with_the_enum_unit() {
    let mut u = Unit::new(&unit(ENUM));
    let capacity = u.i32("varde_input_capacity");
    let o = u.compile_len(capacity.wrapping_add(1));
    assert_eq!(o.status, 2);
    assert!(o.result.is_empty());
}

#[test]
fn a_unit_recovers_after_an_invalid_input() {
    let mut u = Unit::new(&unit(ENUM));
    assert_eq!(u.compile_bytes(&[0xff]).status, 2);
    let o = u.compile("abc");
    assert_eq!((o.status, o.result.as_slice()), (0, &b"abc"[..]));
    assert!(o.error.is_empty(), "the status-2 text must not linger");
}

// ---- legacy `[UInt8]` stays valid until V10.5 -------------------------

#[test]
fn legacy_bytes_signature_still_transports_the_source() {
    let mut u = Unit::new(LEGACY);
    let o = u.compile("hei æøå");
    assert_eq!(o.status, 0);
    assert_eq!(o.result, "hei æøå".as_bytes());
    assert!(o.error.is_empty());
}

#[test]
fn legacy_bytes_signature_releases_the_returned_array() {
    // Defect 2 of the audit: the returned `[UInt8]` was not released.
    let mut u = Unit::new(LEGACY);
    u.compile("test");
    let live = u.live();
    for i in 0..5 {
        assert_eq!(u.compile("test").status, 0);
        assert_eq!(u.live(), live, "legacy call {i} leaks");
    }
}

// ---- rejection: signatures and the enum shape --------------------------

#[test]
fn a_throwing_compiler_function_is_rejected() {
    // Defect 1 of the audit: `throws` leaves the global error register set
    // and nothing in the ABI would look at it.
    for (ret, value) in [
        (
            "Kompileringsresultat",
            "Kompileringsresultat.ok(kilde.bytes)",
        ),
        ("[UInt8]", "kilde.bytes"),
    ] {
        let src = format!(
            "{ENUM}
kompilator Ekko {{
    fn kompilere(kilde: String) throws -> {ret} {{
        return {value}
    }}
}}
"
        );
        let message = rejected(&src);
        assert!(message.contains("kompilere"), "{ret}: {message}");
        assert!(message.contains("throws"), "{ret}: {message}");
    }
}

#[test]
fn an_async_compiler_function_is_rejected() {
    let src = format!(
        "{ENUM}
kompilator Ekko {{
    async fn kompilere(kilde: String) -> Kompileringsresultat {{
        return Kompileringsresultat.ok(kilde.bytes)
    }}
}}
"
    );
    assert!(rejected(&src).contains("kompilere"));
}

#[test]
fn the_prelude_result_is_not_the_abi() {
    // Defect 3 of the audit: `Result` was recognised by name.
    let src = "kompilator Ekko {
    fn kompilere(kilde: String) -> Result<[UInt8], String> {
        Result.ok(kilde.bytes)
    }
}
";
    let message = rejected(src);
    assert!(message.contains("Kompileringsresultat"), "{message}");
    assert!(message.contains("ok([UInt8])"), "{message}");
    assert!(message.contains("feil(String)"), "{message}");
}

#[test]
fn a_user_enum_that_is_not_the_required_shape_is_rejected() {
    let near_misses: [(&str, &str, &str); 7] = [
        (
            "wrong name",
            "enum Resultat {\n    ok([UInt8])\n    feil(String)\n}\n",
            "Resultat",
        ),
        (
            "extra case",
            "enum Kompileringsresultat {\n    ok([UInt8])\n    feil(String)\n    avbrutt\n}\n",
            "Kompileringsresultat",
        ),
        (
            "missing case",
            "enum Kompileringsresultat {\n    ok([UInt8])\n}\n",
            "Kompileringsresultat",
        ),
        (
            "wrong ok payload",
            "enum Kompileringsresultat {\n    ok(String)\n    feil(String)\n}\n",
            "Kompileringsresultat",
        ),
        (
            "wrong feil payload",
            "enum Kompileringsresultat {\n    ok([UInt8])\n    feil(Int)\n}\n",
            "Kompileringsresultat",
        ),
        (
            "two ok fields",
            "enum Kompileringsresultat {\n    ok([UInt8], Int)\n    feil(String)\n}\n",
            "Kompileringsresultat",
        ),
        (
            "renamed case",
            "enum Kompileringsresultat {\n    suksess([UInt8])\n    feil(String)\n}\n",
            "Kompileringsresultat",
        ),
    ];
    for (what, decl, name) in near_misses {
        // A body that type-checks against the near-miss declaration, so that
        // the rejection must come from the ABI check and nothing else.
        let body = match what {
            "missing case" => format!("{name}.ok(kilde.bytes)"),
            "wrong feil payload" => format!("{name}.feil(1)"),
            _ => format!("{name}.feil(\"x\")"),
        };
        let src = format!(
            "{decl}
kompilator Ekko {{
    fn kompilere(kilde: String) -> {name} {{
        return {body}
    }}
}}
"
        );
        // The fixture body may itself fail to type-check for some shapes;
        // either way the unit must not compile, and an ABI rejection must
        // point at the required declaration.
        match varde_cli::compile(&src) {
            Err(errors) => {
                let message: Vec<_> = errors.iter().map(|d| d.message.as_str()).collect();
                assert!(
                    message
                        .iter()
                        .any(|m| m
                            .contains("enum Kompileringsresultat { ok([UInt8]) feil(String) }")),
                    "{what}: not rejected by the ABI check: {message:?}"
                );
            }
            Ok(_) => panic!("{what}: the near miss was accepted"),
        }
    }
}

#[test]
fn a_generic_kompileringsresultat_is_rejected() {
    let src = "enum Kompileringsresultat<T> {
    ok([UInt8])
    feil(String)
}

kompilator Ekko {
    fn kompilere(kilde: String) -> Kompileringsresultat<Int> {
        return Kompileringsresultat.feil(\"x\")
    }
}
";
    assert!(varde_cli::compile(src).is_err());
}

#[test]
fn a_compiler_unit_needs_the_required_function() {
    let errors = varde_cli::compile("kompilator Tom {\n}\n").expect_err("the unit is incomplete");
    assert!(
        errors[0].message.contains("kompilere"),
        "{}",
        errors[0].message
    );
}

// ---- the host-visible surface -------------------------------------------

fn export_names(src: &str) -> Vec<String> {
    let wasm = varde_cli::compile(src).expect("compiles");
    let module = varde_wasm::decode::decode(&wasm).expect("decodes");
    let mut names: Vec<String> = module
        .exports
        .iter()
        .filter(|e| matches!(e.kind, varde_wasm::decode::ExternKind::Func))
        .map(|e| e.name.to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn the_export_list_is_exactly_the_v9_abi() {
    let mut expected: Vec<String> = [
        "varde_compile",
        "varde_error_len",
        "varde_error_ptr",
        "varde_input_capacity",
        "varde_input_ptr",
        "varde_live",
        "varde_result_len",
        "varde_result_ptr",
    ]
    .map(String::from)
    .to_vec();
    expected.sort();
    assert_eq!(export_names(&unit(ENUM)), expected);
}

#[test]
fn legacy_and_enum_units_export_the_same_surface() {
    assert_eq!(export_names(LEGACY), export_names(&unit(ENUM)));
}
