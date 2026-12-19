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
    let err = registry::publish(&register, &again).unwrap_err().english;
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
    let err = registry::fetch(&register, "dato", v("1.0.0"))
        .unwrap_err()
        .english;
    assert!(err.contains("does not match its checksum"), "{err}");
    // An added file is found too.
    std::fs::write(&file, "fn dag() -> Int { 1 }\n").unwrap();
    assert!(registry::fetch(&register, "dato", v("1.0.0")).is_ok());
    std::fs::write(register.join("dato/1.0.0/ekstra.varde"), "fn x() {}\n").unwrap();
    assert!(registry::fetch(&register, "dato", v("1.0.0")).is_err());
    // A missing package is said so.
    let err = registry::fetch(&register, "dato", v("9.9.9"))
        .unwrap_err()
        .english;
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
            .english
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
            .english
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
            .english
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

#[test]
fn names_cannot_leave_the_register_and_symlinks_and_odd_files_are_not_followed() {
    let root = temp("escape");
    let register = root.join("register");
    let src = root.join("src");
    package(&src, "dato", "1.0.0", "fn dag() -> Int { 1 }\n");
    registry::publish(&register, &src).unwrap();
    // A name with a path in it finds nothing, even if the folder exists.
    std::fs::create_dir_all(root.join("outside/1.0.0")).unwrap();
    for name in ["../outside", "a/b", "..", "a.b"] {
        assert!(
            registry::versions(&register, name).unwrap().is_empty(),
            "{name}"
        );
        let e = registry::fetch(&register, name, v("1.0.0"))
            .unwrap_err()
            .english;
        assert!(e.contains("is not in the register"), "{name}: {e}");
    }
    // A register folder that does not exist is an error, not an empty register.
    let e = registry::versions(&root.join("nope"), "dato").unwrap_err();
    assert!(e.english.contains("does not exist") && e.norwegian.contains("finnes ikke"));
    #[cfg(unix)]
    {
        // A link to a file or a folder outside is not part of the package.
        let hidden = root.join("hidden");
        std::fs::create_dir_all(&hidden).unwrap();
        std::fs::write(hidden.join("secret.varde"), "fn hemmelig() {}\n").unwrap();
        let linked = root.join("linked");
        package(&linked, "dato", "2.0.0", "fn dag() -> Int { 1 }\n");
        std::os::unix::fs::symlink(hidden.join("secret.varde"), linked.join("link.varde")).unwrap();
        std::os::unix::fs::symlink(&hidden, linked.join("linkdir")).unwrap();
        let files = registry::read_files(&linked).unwrap();
        assert!(
            files
                .iter()
                .all(|(p, _)| !p.contains("link") && !p.contains("secret")),
            "{files:?}"
        );
        // A file name with a line break would forge the checksum framing.
        std::fs::write(linked.join("a\nb.varde"), "fn x() {}\n").unwrap();
        let e = registry::read_files(&linked).unwrap_err();
        assert!(e.english.contains("line break") && e.norwegian.contains("linjeskift"));
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_register_package_may_not_point_at_a_folder_by_path() {
    let root = temp("pathdep");
    let register = root.join("register");
    let entry = register.join("ond/1.0.0");
    std::fs::create_dir_all(&entry).unwrap();
    std::fs::write(
        entry.join("varde.pkg"),
        "navn = \"ond\"\nversjon = \"1.0.0\"\n[avhengigheter]\nhemmelig = { sti = \"../../../hemmelig\" }\n",
    )
    .unwrap();
    std::fs::write(entry.join("a.varde"), "fn a() {}\n").unwrap();
    // A correct checksum file: the check on paths is separate from it.
    let sum = registry::load(&entry).unwrap().checksum;
    std::fs::write(entry.join("SHA256"), format!("{sum}\n")).unwrap();
    let e = registry::fetch(&register, "ond", v("1.0.0")).unwrap_err();
    assert!(
        e.english
            .contains("by path, which a register package may not"),
        "{}",
        e.english
    );
    assert!(e.norwegian.contains("med sti"), "{}", e.norwegian);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_version_folder_must_hold_what_its_path_says_and_not_be_a_link() {
    let root = temp("mismatch");
    let register = root.join("register");
    let src = root.join("src");
    package(&src, "dato", "1.0.0", "fn dag() -> Int { 1 }\n");
    registry::publish(&register, &src).unwrap();
    // 1.0.0 copied under the name of 1.5.0: the checksum is right, the identity is not.
    std::fs::create_dir_all(register.join("dato/1.5.0")).unwrap();
    std::fs::remove_dir_all(register.join("dato/1.5.0")).unwrap();
    let status = std::process::Command::new("cp")
        .arg("-r")
        .arg(register.join("dato/1.0.0"))
        .arg(register.join("dato/1.5.0"))
        .status()
        .unwrap();
    assert!(status.success());
    let e = registry::fetch(&register, "dato", v("1.5.0")).unwrap_err();
    assert!(e.english.contains("holds dato 1.0.0"), "{}", e.english);
    assert!(
        e.norwegian.contains("inneholder dato 1.0.0"),
        "{}",
        e.norwegian
    );
    // Hidden folders in a version folder are not part of it.
    std::fs::create_dir_all(register.join("dato/1.0.0/.skjult")).unwrap();
    std::fs::write(register.join("dato/1.0.0/.skjult/x.varde"), "fn x() {}\n").unwrap();
    assert!(registry::fetch(&register, "dato", v("1.0.0")).is_ok());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(register.join("dato/1.0.0"), register.join("dato/1.2.0"))
            .unwrap();
        let found = registry::versions(&register, "dato").unwrap();
        assert!(!found.contains(&v("1.2.0")), "{found:?}");
        assert!(registry::fetch(&register, "dato", v("1.2.0")).is_err());
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_register_inside_the_package_is_refused() {
    let root = temp("inside");
    let src = root.join("src");
    package(&src, "dato", "1.0.0", "fn dag() -> Int { 1 }\n");
    for register in [src.join("reg"), src.join("a/b/reg")] {
        let e = registry::publish(&register, &src).unwrap_err();
        assert!(e.english.contains("is inside the package"), "{}", e.english);
        assert!(
            e.norwegian.contains("ligger inne i pakken"),
            "{}",
            e.norwegian
        );
        assert!(!register.exists(), "nothing may be created");
    }
    assert!(registry::publish(&root.join("reg"), &src).is_ok());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn odd_files_in_a_package_and_a_leftover_from_a_failed_publish() {
    let root = temp("odd");
    let register = root.join("register");
    let src = root.join("src");
    package(&src, "dato", "1.0.0", "fn dag() -> Int { 1 }\n");
    // A `varde.pkg` deeper down is not the package's manifest.
    std::fs::create_dir_all(src.join("dyp")).unwrap();
    std::fs::write(src.join("dyp/varde.pkg"), "navn = \"x\"\n").unwrap();
    let files = registry::read_files(&src).unwrap();
    assert!(files.iter().all(|(p, _)| p != "dyp/varde.pkg"), "{files:?}");
    #[cfg(unix)]
    {
        // A carriage return in a name is refused like a line feed.
        std::fs::write(src.join("a\rb.varde"), "fn x() {}\n").unwrap();
        let e = registry::read_files(&src).unwrap_err();
        assert!(e.english.contains("line break"), "{}", e.english);
        std::fs::remove_file(src.join("a\rb.varde")).unwrap();
        // A link to the package's own folder does not slip the register inside it.
        let link = root.join("srclink");
        std::os::unix::fs::symlink(&src, &link).unwrap();
        let e = registry::publish(&link.join("reg"), &src).unwrap_err();
        assert!(e.english.contains("is inside the package"), "{}", e.english);
        assert!(!src.join("reg").exists());
    }
    // A half-written folder from an earlier failed publish is replaced.
    let stale = register.join("dato/.new-1.0.0");
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::write(stale.join("spor.varde"), "fn spor() {}\n").unwrap();
    registry::publish(&register, &src).unwrap();
    let loaded = registry::fetch(&register, "dato", v("1.0.0")).unwrap();
    assert!(loaded.files.iter().all(|(p, _)| p != "spor.varde"));
    assert!(!register.join("dato/.new-1.0.0").exists());
    std::fs::remove_dir_all(&root).ok();
}
