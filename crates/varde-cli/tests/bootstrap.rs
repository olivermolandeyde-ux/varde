// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1: the harness must not pretend that a bootstrap stage exists.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use varde_cli::bootstrap::{Artifact, Harness, Report, Stage, verify_identical};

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

/// A compiler that hands the source back as its "module".
const FIXTURE: &str = "enum Kompileringsresultat {
    ok([UInt8])
    feil(String)
}
kompilator Mini {
    fn kompilere(kilde: String) -> Kompileringsresultat {
        return Kompileringsresultat.ok(kilde.bytes)
    }
}
";

/// A compiler that rejects every source.
const REJECTS: &str = "enum Kompileringsresultat {
    ok([UInt8])
    feil(String)
}
kompilator Nei {
    fn kompilere(kilde: String) -> Kompileringsresultat {
        return Kompileringsresultat.feil(\"no good\")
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

/// Stage2 is made by running stage1; when stage1 rejects the source, the
/// error says so and carries the diagnostics, and nothing is stored.
#[test]
fn a_stage_that_rejects_the_source_is_an_error() {
    let root = workspace();
    let source = root.join("main.varde");
    std::fs::write(&source, REJECTS).unwrap();
    let work = root.join("out");
    let harness = Harness::new(&source, &work);
    harness.run(Stage::Stage1).expect("stage0 builds it");
    let error = harness.run(Stage::Stage2).expect_err("stage1 says no");
    assert!(error.contains("rejected the compiler source"), "{error}");
    assert!(error.contains("no good"), "{error}");
    assert!(!work.join("stage2.wasm").exists());
    std::fs::remove_dir_all(root).unwrap();
}

/// A source larger than the unit's 4 MiB input buffer is the harness's
/// error, not a stored stage.
#[test]
fn a_source_the_unit_cannot_take_is_an_error() {
    let root = workspace();
    let source = root.join("main.varde");
    let mut text = FIXTURE.to_string();
    while text.len() <= (4 << 20) {
        text.push_str("// padding to pass the input capacity of the compiler unit\n");
    }
    std::fs::write(&source, text).unwrap();
    let work = root.join("out");
    let harness = Harness::new(&source, &work);
    harness.run(Stage::Stage1).expect("stage0 builds it");
    let error = harness.run(Stage::Stage2).expect_err("too large");
    assert!(
        error.contains("larger than the unit's input buffer"),
        "{error}"
    );
    assert!(!work.join("stage2.wasm").exists());
    std::fs::remove_dir_all(root).unwrap();
}

/// The whole chain stops at the first stage that is not a module, and
/// leaves no stage3 behind.
#[test]
fn the_whole_chain_stops_at_a_broken_stage() {
    let root = workspace();
    let source = root.join("main.varde");
    std::fs::write(&source, FIXTURE).unwrap();
    let work = root.join("out");
    let error = Harness::new(&source, &work)
        .bootstrap()
        .expect_err("stage2 is not a module");
    assert!(error.contains("not a WebAssembly module"), "{error}");
    assert!(work.join("stage1.wasm").exists());
    assert!(!work.join("stage2.wasm").exists());
    assert!(!work.join("stage3.wasm").exists());
    std::fs::remove_dir_all(root).unwrap();
}

fn stages_with(dir: &std::path::Path, bytes: [&[u8]; 3]) -> Vec<Artifact> {
    [Stage::Stage1, Stage::Stage2, Stage::Stage3]
        .into_iter()
        .zip(bytes)
        .map(|(stage, b)| {
            let path = dir.join(stage.artifact());
            std::fs::write(&path, b).unwrap();
            Artifact {
                stage,
                path,
                bytes: b.len(),
            }
        })
        .collect()
}

/// D140: a bootstrap is only a bootstrap when all three stages are the same
/// bytes. One deviating byte in any of them, or in two of them in the same
/// way, is an error that says where the first difference is.
#[test]
fn the_report_needs_all_three_stages_to_be_identical() {
    let root = workspace();
    let wasm: &[u8] = b"\0asm\x01\0\0\0abcdef";
    let mut other = wasm.to_vec();
    other[10] ^= 1;

    let good = stages_with(&root, [wasm, wasm, wasm]);
    let report = Report::judge(good, vec![1.0, 2.0, 3.0], vec![5, 5]).expect("identical");
    assert!(report.stage1_equals_stage2);

    // stage3 deviates by one byte.
    let bad = stages_with(&root, [wasm, wasm, &other]);
    let error = Report::judge(bad, vec![], vec![]).expect_err("stage3 differs");
    assert!(error.contains("differ"), "{error}");
    assert!(error.contains("first difference at byte 10"), "{error}");

    // stage2 and stage3 are the same, but not what stage1 is: the case
    // that `stage2 == stage3` alone would let through.
    let bad = stages_with(&root, [wasm, &other, &other]);
    let error = Report::judge(bad, vec![], vec![]).expect_err("stage1 differs");
    assert!(error.contains("not the one Rust makes"), "{error}");

    let error = Report::judge(vec![], vec![], vec![]).expect_err("no stages");
    assert!(error.contains("three stages"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}
