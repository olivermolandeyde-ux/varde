// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V13.3: the register.

use std::path::{Path, PathBuf};

use varde_cli::registry;
use varde_cli::semver::Version;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("varde-reg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn package(dir: &Path, name: &str, version: &str, body: &str) {
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(
        dir.join("varde.pkg"),
        format!("navn = \"{name}\"\nversjon = \"{version}\"\n"),
    )
    .unwrap();
    std::fs::write(dir.join("lib.varde"), body).unwrap();
    std::fs::write(dir.join("sub/mer.varde"), "fn mer() -> Int { 2 }\n").unwrap();
    // Not part of a package.
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(dir.join("target/skip.varde"), "fn (").unwrap();
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn a_package_is_published_and_read_back_with_its_checksum() {
    let root = temp("roundtrip");
    let src = root.join("src");
    package(&src, "dato", "1.0.0", "fn dag() -> Int { 1 }\n");
    let register = root.join("register");
    let published = registry::publish(&register, &src).unwrap();
    assert_eq!(
        (published.name.as_str(), published.version),
        ("dato", v("1.0.0"))
    );
    assert_eq!(published.checksum.len(), 64);

    let fetched = registry::fetch(&register, "dato", v("1.0.0")).unwrap();
    assert_eq!(fetched.checksum, published.checksum);
    let paths: Vec<&str> = fetched.files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["lib.varde", "sub/mer.varde", "varde.pkg"]);
    // The checksum is the one of the folder it came from.
    assert_eq!(registry::load(&src).unwrap().checksum, published.checksum);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn versions_are_listed_in_order_and_never_replaced() {
    let root = temp("versions");
    let register = root.join("register");
    for (version, body) in [
        ("1.10.0", "fn a() -> Int { 3 }\n"),
        ("1.2.0", "fn a() -> Int { 1 }\n"),
        ("1.2.1", "fn a() -> Int { 2 }\n"),
    ] {
        let src = root.join(format!("src-{version}"));
        package(&src, "dato", version, body);
        registry::publish(&register, &src).unwrap();
    }
    assert_eq!(
        registry::versions(&register, "dato").unwrap(),
        [v("1.2.0"), v("1.2.1"), v("1.10.0")]
    );
    assert!(registry::versions(&register, "ukjent").unwrap().is_empty());
    // Publishing the same version again, even with other content, is refused.
    let again = root.join("again");
    package(&again, "dato", "1.2.0", "fn a() -> Int { 99 }\n");
    let err = registry::publish(&register, &again).unwrap_err();
    assert!(err.contains("already in the register"), "{err}");
    let kept = registry::fetch(&register, "dato", v("1.2.0")).unwrap();
    assert!(String::from_utf8_lossy(&kept.files[0].1).contains("{ 1 }"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_changed_file_in_the_register_is_found_by_the_checksum() {
    let root = temp("tamper");
    let src = root.join("src");
    package(&src, "dato", "1.0.0", "fn dag() -> Int { 1 }\n");
    let register = root.join("register");
    registry::publish(&register, &src).unwrap();
    let file = register.join("dato/1.0.0/lib.varde");
    std::fs::write(&file, "fn dag() -> Int { 2 }\n").unwrap();
    let err = registry::fetch(&register, "dato", v("1.0.0")).unwrap_err();
    assert!(err.contains("does not match its checksum"), "{err}");
    // An added file is found too.
    std::fs::write(&file, "fn dag() -> Int { 1 }\n").unwrap();
    assert!(registry::fetch(&register, "dato", v("1.0.0")).is_ok());
    std::fs::write(register.join("dato/1.0.0/ekstra.varde"), "fn x() {}\n").unwrap();
    assert!(registry::fetch(&register, "dato", v("1.0.0")).is_err());
    // A missing package is said so.
    let err = registry::fetch(&register, "dato", v("9.9.9")).unwrap_err();
    assert!(err.contains("is not in the register"), "{err}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn what_cannot_be_published_is_refused() {
    let root = temp("refuse");
    let register = root.join("register");
    // No manifest.
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::write(empty.join("a.varde"), "fn a() {}\n").unwrap();
    assert!(
        registry::publish(&register, &empty)
            .unwrap_err()
            .contains("no varde.pkg")
    );
    // A manifest but no source.
    let none = root.join("none");
    std::fs::create_dir_all(&none).unwrap();
    std::fs::write(
        none.join("varde.pkg"),
        "navn = \"a\"\nversjon = \"1.0.0\"\n",
    )
    .unwrap();
    assert!(
        registry::publish(&register, &none)
            .unwrap_err()
            .contains("no .varde files")
    );
    // A path dependency.
    let by_path = root.join("by_path");
    std::fs::create_dir_all(&by_path).unwrap();
    std::fs::write(
        by_path.join("varde.pkg"),
        "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\nb = { sti = \"../b\" }\n",
    )
    .unwrap();
    std::fs::write(by_path.join("a.varde"), "fn a() {}\n").unwrap();
    assert!(
        registry::publish(&register, &by_path)
            .unwrap_err()
            .contains("by path")
    );
    // Nothing half-written is left behind.
    assert!(!register.join("a").join("1.0.0").exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn the_checksum_depends_on_names_content_and_boundaries() {
    let a = vec![("a.varde".to_string(), b"xy".to_vec())];
    let renamed = vec![("b.varde".to_string(), b"xy".to_vec())];
    let changed = vec![("a.varde".to_string(), b"xz".to_vec())];
    // Two files must differ from one file holding the same bytes.
    let split = vec![
        ("a.varde".to_string(), b"x".to_vec()),
        ("c.varde".to_string(), b"y".to_vec()),
    ];
    // A file whose text imitates the framing of a second file.
    let forged = vec![("a.varde".to_string(), b"x\nc.varde\ny".to_vec())];
    let sums: Vec<String> = [&a, &renamed, &changed, &split, &forged]
        .iter()
        .map(|f| registry::checksum(f))
        .collect();
    for i in 0..sums.len() {
        for j in i + 1..sums.len() {
            assert_ne!(sums[i], sums[j], "{i} {j}");
        }
    }
    assert_eq!(registry::checksum(&a), registry::checksum(&a.clone()));
}
