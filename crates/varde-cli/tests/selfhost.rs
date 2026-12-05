// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V9: the compiler, compiled to `wasm32-wasip1`, runs on Varde's own engine
//! (`varde-wasm`) and builds Varde programs there.
//!
//! These tests are ignored by default because they need the WASI artifact.
//! `just selfhost` builds it and runs `cargo test --release -- --ignored`.

use std::path::{Path, PathBuf};

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// The only WASI function the compiler needs while building: Rust's
/// `HashMap` seeds itself with `random_get`. The host is deterministic, so
/// two runs with the same source emit the same bytes.
struct Wasi {
    seed: u64,
}

impl Wasi {
    fn new() -> Self {
        Self {
            seed: 0x9e37_79b9_7f4a_7c15,
        }
    }
}

impl Host for Wasi {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        match (module, name) {
            ("wasi_snapshot_preview1", "random_get") => {
                let ptr = args
                    .first()
                    .and_then(|v| v.as_i32())
                    .ok_or(Trap::TypeMismatch)? as u32 as usize;
                let len = args
                    .get(1)
                    .and_then(|v| v.as_i32())
                    .ok_or(Trap::TypeMismatch)? as u32 as usize;
                let mut bytes = vec![0u8; len];
                for byte in &mut bytes {
                    self.seed ^= self.seed << 13;
                    self.seed ^= self.seed >> 7;
                    self.seed ^= self.seed << 17;
                    *byte = self.seed as u8;
                }
                memory
                    .write(ptr, &bytes)
                    .map_err(|_| Trap::Host("random_get: buffer is outside memory".into()))?;
                Ok(vec![Value::i32(0)])
            }
            _ => Err(Trap::Host(format!("unsupported import {module}.{name}"))),
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn wasm_path() -> PathBuf {
    match std::env::var("VARDE_SELFHOST_WASM") {
        Ok(path) => PathBuf::from(path),
        Err(_) => root().join("target/wasm32-wasip1/release/varde_selfhost.wasm"),
    }
}

/// One compiler instance: the module owns its bytes and its memory.
struct Compiler {
    instance: Instance<'static>,
    host: Wasi,
}

impl Compiler {
    fn load() -> Self {
        let path = wasm_path();
        let bytes = std::fs::read(&path).unwrap_or_else(|e| {
            panic!(
                "{}: {e}; run `just selfhost` to build the compiler first",
                path.display()
            )
        });
        // The compiler imports WASI functions, but this ABI never calls them.
        let instance = Instance::from_owned(bytes, u64::MAX).expect("the compiler module loads");
        Self {
            instance,
            host: Wasi::new(),
        }
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Vec<Value> {
        self.instance
            .invoke(&mut self.host, name, args)
            .unwrap_or_else(|trap| panic!("{name}: trap {trap}"))
    }

    fn i32(&mut self, name: &str) -> u32 {
        self.call(name, &[])
            .first()
            .and_then(|v| v.as_i32())
            .unwrap_or_else(|| panic!("{name} has no i32 result")) as u32
    }

    fn bytes_at(&self, ptr: u32, len: u32) -> Vec<u8> {
        if len == 0 {
            return Vec::new();
        }
        self.instance
            .memory()
            .read(ptr as usize, len as usize)
            .expect("the compiler's buffer is inside its memory")
            .to_vec()
    }

    fn compile(&mut self, src: &str) -> Result<Vec<u8>, String> {
        let capacity = self.i32("varde_input_capacity");
        assert!(
            src.len() <= capacity as usize,
            "source is {} bytes, capacity is {capacity}",
            src.len()
        );
        let input = self.i32("varde_input_ptr");
        self.instance
            .memory_mut()
            .write(input as usize, src.as_bytes())
            .expect("source fits the input buffer");
        let status = self.call("varde_compile", &[Value::i32(src.len() as i32)])[0]
            .as_i32()
            .expect("a status");
        let (ptr, len) = if status == 0 {
            (self.i32("varde_result_ptr"), self.i32("varde_result_len"))
        } else {
            (self.i32("varde_error_ptr"), self.i32("varde_error_len"))
        };
        let bytes = self.bytes_at(ptr, len);
        match status {
            0 => Ok(bytes),
            1 => Err(String::from_utf8_lossy(&bytes).into_owned()),
            other => panic!(
                "compile returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ),
        }
    }
}

/// Every example with a `.expected` file, as `(name, source, expected)`.
fn main_examples() -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root().join("examples")).expect("examples/") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let Ok(expected) = std::fs::read_to_string(path.with_extension("expected")) else {
            continue;
        };
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&path).expect("readable example");
        found.push((name, src, expected));
    }
    found.sort();
    found
}

#[test]
#[ignore = "needs the WASI compiler; run via `just selfhost`"]
fn the_compiler_builds_the_whole_example_corpus_on_our_engine() {
    let examples = main_examples();
    assert!(examples.len() >= 15, "only {} examples", examples.len());
    let mut compiler = Compiler::load();
    let mut failures = Vec::new();
    for (name, src, expected) in &examples {
        let native = varde_cli::compile(src).expect("the native compiler builds the example");
        match compiler.compile(src) {
            Ok(wasm) if wasm == native => {}
            Ok(wasm) => failures.push(format!(
                "{name}: the WASM compiler emitted {} bytes, the native one {}",
                wasm.len(),
                native.len()
            )),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
        // The module must also run on the same engine that ran the compiler.
        let wasm = compiler.compile(src).expect("builds");
        match varde_host_mock::run(&wasm) {
            Ok(output) if output.log == *expected && output.live == Some(0) => {}
            Ok(output) => failures.push(format!(
                "{name}: live {:?}, got {:?}, expected {expected:?}",
                output.live, output.log
            )),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs the WASI compiler; run via `just selfhost`"]
fn a_syntax_error_comes_back_as_a_diagnostic() {
    let mut compiler = Compiler::load();
    let error = compiler
        .compile("fn main() {\n    let x = \n}\n")
        .expect_err("the source is invalid");
    assert!(error.contains("error"), "{error}");
    assert!(error.contains("<selfhost>"), "{error}");
    assert!(error.contains("expected an expression"), "{error}");
}

#[test]
#[ignore = "needs the WASI compiler; run via `just selfhost`"]
fn a_source_larger_than_the_buffer_is_refused() {
    let mut compiler = Compiler::load();
    let capacity = compiler.i32("varde_input_capacity");
    // The host cannot write past the buffer, so call the guard directly.
    let status = compiler.call("varde_compile", &[Value::i32(capacity as i32 + 1)])[0]
        .as_i32()
        .expect("a status");
    assert_eq!(status, 2);
    let ptr = compiler.i32("varde_error_ptr");
    let len = compiler.i32("varde_error_len");
    let error = String::from_utf8(compiler.bytes_at(ptr, len)).expect("UTF-8 diagnostics");
    assert!(error.contains("larger"), "{error}");
}

/// V10.1b conformance: the Rust compiler module and a Varde `kompilator`
/// unit (see `compiler_unit.rs`) must agree on the host-visible ABI, so the
/// Tindr side can treat them alike: the same capacity, the same statuses for
/// invalid input, and the same meaning of each status. Both clear the two output buffers at the start of every call, so the
/// buffer that does not match the status is always empty.
#[test]
#[ignore = "needs the WASI compiler; run via `just selfhost`"]
fn the_rust_module_agrees_with_the_varde_unit_abi() {
    let mut compiler = Compiler::load();
    assert_eq!(compiler.i32("varde_input_capacity"), 4 << 20);

    // Non-UTF-8 input: status 2 and a UTF-8 diagnostic mentioning UTF-8.
    let input = compiler.i32("varde_input_ptr");
    compiler
        .instance
        .memory_mut()
        .write(input as usize, &[0xff, 0xfe])
        .expect("two bytes fit");
    let status = compiler.call("varde_compile", &[Value::i32(2)])[0]
        .as_i32()
        .expect("a status");
    assert_eq!(status, 2);
    let (ptr, len) = (
        compiler.i32("varde_error_ptr"),
        compiler.i32("varde_error_len"),
    );
    let error = String::from_utf8(compiler.bytes_at(ptr, len)).expect("UTF-8 diagnostics");
    assert!(error.contains("UTF-8"), "{error}");
    assert_eq!(compiler.i32("varde_result_len"), 0);

    // Source error: status 1 and diagnostic text.
    assert!(compiler.compile("fn main() {\n    let x = \n}\n").is_err());
    assert!(compiler.i32("varde_error_len") > 0);
    assert_eq!(compiler.i32("varde_result_len"), 0);

    // Success after failure: status 0 and a module.
    let wasm = compiler
        .compile("fn main() {\n    print(\"hei\")\n}\n")
        .expect("valid source builds");
    assert!(wasm.starts_with(b"\0asm"));
    assert_eq!(compiler.i32("varde_error_len"), 0);
}
