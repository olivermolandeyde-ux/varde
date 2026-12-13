// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1: the harness must not pretend that a bootstrap stage exists.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use varde_cli::bootstrap::{Harness, Stage, verify_identical};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn workspace() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "varde-bootstrap-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("temp workspace");
    root
}

const FIXTURE: &str = "kompilator Mini {
    fn kompilere(kilde: String) -> [UInt8] {
        kilde.bytes
    }
}
";

#[test]
fn stage_zero_builds_a_stage_one_artifact() {
    let root = workspace();
    let source = root.join("main.varde");
    std::fs::write(&source, FIXTURE).unwrap();
    let work = root.join("out");
    let artifact = Harness::new(&source, &work)
        .build_stage1()
        .expect("stage0 builds the fixture");
    assert_eq!(artifact.stage, Stage::Stage1);
    assert_eq!(artifact.path, work.join("stage1.wasm"));
    let wasm = std::fs::read(&artifact.path).unwrap();
    assert!(wasm.starts_with(b"\0asm"));
    assert_eq!(artifact.bytes, wasm.len());
    std::fs::remove_dir_all(root).unwrap();
}

/// V10.1 refused stage1-3 outright. From V10.7 they are real, so what
/// stays true is that a stage is never faked: it is made from the stage
/// before it, or it is an error that says what is missing.
#[test]
fn a_stage_needs_the_stage_before_it() {
    let root = workspace();
    let harness = Harness::new(root.join("missing.varde"), root.join("out"));
    for stage in [Stage::Stage2, Stage::Stage3] {
        let error = harness.run(stage).expect_err("there is no earlier stage");
        assert!(error.contains("run the earlier stage first"), "{error}");
        assert!(stage.is_implemented());
    }
    let error = harness.run(Stage::Stage1).expect_err("there is no source");
    assert!(error.contains("missing.varde"), "{error}");
    let error = harness.run(Stage::Stage0).expect_err("stage0 is Rust");
    assert!(error.contains("Rust compiler"), "{error}");
    assert!(!root.join("out").join("stage2.wasm").exists());
    assert!(!root.join("out").join("stage3.wasm").exists());
    std::fs::remove_dir_all(root).unwrap();
}

/// The fixture compiler hands the source back as its "module". Stage2 is
/// then not a WebAssembly module, and the harness says so instead of
/// storing it as a stage.
#[test]
fn a_stage_that_is_not_a_module_is_not_stored() {
    let root = workspace();
    let source = root.join("main.varde");
    std::fs::write(&source, FIXTURE).unwrap();
    let work = root.join("out");
    let harness = Harness::new(&source, &work);
    harness
        .run(Stage::Stage1)
        .expect("stage0 builds the fixture");
    let error = harness
        .run(Stage::Stage2)
        .expect_err("the output is not a module");
    assert!(error.contains("not a WebAssembly module"), "{error}");
    assert!(!work.join("stage2.wasm").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_compiler_source_is_an_error_not_a_fake_artifact() {
    let root = workspace();
    let harness = Harness::new(root.join("missing.varde"), root.join("out"));
    let error = harness.build_stage1().expect_err("there is no source");
    assert!(error.contains("missing.varde"), "{error}");
    assert!(!root.join("out").join("stage1.wasm").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn byte_identity_is_checked_only_when_both_artifacts_exist() {
    let root = workspace();
    let two = root.join("stage2.wasm");
    let three = root.join("stage3.wasm");
    std::fs::write(&two, b"abc").unwrap();
    std::fs::write(&three, b"abc").unwrap();
    assert!(verify_identical(&two, &three).is_ok());
    std::fs::write(&three, b"abd").unwrap();
    let error = verify_identical(&two, &three).expect_err("different bytes");
    assert!(error.contains("differ"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}
