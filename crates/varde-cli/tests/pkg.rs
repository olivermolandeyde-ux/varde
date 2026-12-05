// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V8: `varde pkg`, the manifest, the `.tindrapp` container and the lock.

use std::process::Command;

use varde_cli::json::Json;

const VARDE: &str = env!("CARGO_BIN_EXE_varde");

const APP: &str = "app Teller {\n    uses filer: Files\n    uses nett: Net\n    @tilstand var antall = 0\n    vis {\n        Tekst(\"Trykk\")\n    }\n}\n";

const SERVICE: &str = "tjeneste Lager {\n    uses klokke: Clock\n    var n = 0\n    melding hent() -> Int { n }\n    restart .alltid(maks: 5, perSekunder: 60)\n}\n";

fn package(src: &str, path: &str) -> varde_cli::pkg::Package {
    let wasm = varde_cli::compile(src).unwrap_or_else(|errors| panic!("{errors:?}"));
    varde_cli::pkg::assemble(src, path, &wasm, None).expect("a package")
}

#[test]
fn manifest_lists_what_the_app_asks_for() {
    let app = package(APP, "examples/Teller.varde");
    let manifest = Json::parse(&app.manifest).expect("manifest is JSON");
    assert_eq!(manifest.get("format").and_then(Json::int), Some(1));
    assert_eq!(
        manifest.get("contract").and_then(Json::str),
        Some(varde_rt::CONTRACT_VERSION)
    );
    assert_eq!(manifest.get("name").and_then(Json::str), Some("Teller"));
    assert_eq!(manifest.get("kind").and_then(Json::str), Some("app"));
    assert_eq!(manifest.get("window").and_then(Json::as_bool), Some(true));
    assert_eq!(manifest.get("restart"), Some(&Json::Null));
    let uses = manifest.get("uses").and_then(Json::arr).expect("uses");
    assert_eq!(uses.len(), 2);
    assert_eq!(uses[0].get("name").and_then(Json::str), Some("filer"));
    assert_eq!(uses[0].get("type").and_then(Json::str), Some("Files"));
    // An app gets the log as 1 and the window as 2.
    assert_eq!(uses[0].get("handle").and_then(Json::int), Some(3));
    assert_eq!(uses[1].get("name").and_then(Json::str), Some("nett"));
    assert_eq!(uses[1].get("handle").and_then(Json::int), Some(4));

    let service = package(SERVICE, "Lager.varde");
    let manifest = Json::parse(&service.manifest).expect("manifest is JSON");
    assert_eq!(manifest.get("kind").and_then(Json::str), Some("service"));
    assert_eq!(manifest.get("window").and_then(Json::as_bool), Some(false));
    let uses = manifest.get("uses").and_then(Json::arr).expect("uses");
    // A service has no window, so its first handle is 2.
    assert_eq!(uses[0].get("handle").and_then(Json::int), Some(2));
    assert_eq!(
        manifest.get("restart").and_then(Json::str),
        Some(".alltid(maks: 5, perSekunder: 60)")
    );
}

#[test]
fn tindrapp_holds_manifest_and_module() {
    let wasm = varde_cli::compile(APP).expect("compiles");
    let package = varde_cli::pkg::assemble(APP, "Teller.varde", &wasm, None).expect("a package");
    assert!(package.bytes.starts_with(varde_cli::pkg::MAGIC));
    let (manifest, module) = varde_cli::pkg::unpack(&package.bytes).expect("reads back");
    assert_eq!(manifest, package.manifest);
    assert_eq!(module, wasm);
    // A broken container is rejected, not guessed at.
    assert!(varde_cli::pkg::unpack(b"not a package").is_err());
    let mut cut = package.bytes.clone();
    cut.truncate(20);
    assert!(varde_cli::pkg::unpack(&cut).is_err());
    // The container is only valid with a module at the end.
    let empty =
        varde_cli::pkg::assemble(APP, "Teller.varde", b"not wasm", None).expect("a package");
    let error = varde_cli::pkg::unpack(&empty.bytes).expect_err("rejects");
    assert!(error.contains("WebAssembly"), "{error}");
}

#[test]
fn check_lock_accepts_an_unchanged_source() {
    let package = package(APP, "examples/Teller.varde");
    varde_cli::pkg::check_lock(&package.lock, &package).expect("matches");
}

#[test]
fn check_lock_detects_a_changed_source() {
    let locked = package(APP, "examples/Teller.varde");
    let changed = APP.replace("\"Trykk\"", "\"Trykk igjen\"");
    let fresh = package(&changed, "examples/Teller.varde");
    let error = varde_cli::pkg::check_lock(&locked.lock, &fresh).expect_err("stale");
    assert!(error.contains("out of date"), "{error}");
}

#[test]
fn lock_is_deterministic_and_follows_the_source() {
    let first = package(APP, "examples/Teller.varde");
    let again = package(APP, "examples/Teller.varde");
    assert_eq!(first.lock, again.lock);
    assert!(
        first.lock.contains("source = \"Teller.varde\""),
        "{}",
        first.lock
    );
    assert!(first.lock.contains("contract = \"0.8\""), "{}", first.lock);
    let changed = APP.replace("\"Trykk\"", "\"Trykk igjen\"");
    let other = package(&changed, "examples/Teller.varde");
    assert_ne!(first.lock, other.lock);
    assert_ne!(
        varde_cli::pkg::fingerprint(APP.as_bytes()),
        varde_cli::pkg::fingerprint(changed.as_bytes())
    );
}

#[test]
fn the_cli_writes_package_and_lock() {
    let dir = std::env::temp_dir().join(format!("varde-pkg-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("Teller.varde");
    let out = dir.join("Teller.tindrapp");
    std::fs::write(&source, APP).unwrap();
    let run = Command::new(VARDE)
        .arg("pkg")
        .arg(&source)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = std::fs::read(&out).unwrap();
    let (manifest, module) = varde_cli::pkg::unpack(&bytes).expect("a package");
    assert!(manifest.contains("\"name\":\"Teller\""), "{manifest}");
    assert_eq!(&module[..8], b"\0asm\x01\0\0\0");
    let lock = std::fs::read_to_string(dir.join("varde.lock")).unwrap();
    assert!(lock.contains("source = \"Teller.varde\""), "{lock}");
    // `--check` passes on the source that wrote the lock and fails after it
    // changes, without writing a package.
    let run = Command::new(VARDE)
        .arg("pkg")
        .arg(&source)
        .arg("--check")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    std::fs::write(&source, APP.replace("\"Trykk\"", "\"Trykk igjen\"")).unwrap();
    let run = Command::new(VARDE)
        .arg("pkg")
        .arg(&source)
        .arg("--check")
        .output()
        .unwrap();
    assert!(!run.status.success(), "a stale lock must fail");
    assert!(
        String::from_utf8_lossy(&run.stderr).contains("out of date"),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        varde_host_mock::run(&module).is_err(),
        "an app is not a `main` program"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
