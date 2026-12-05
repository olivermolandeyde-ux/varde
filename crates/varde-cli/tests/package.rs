// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1: a package is several `.varde` files with checked dependencies.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn package(files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "varde-package-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("temp package");
    for (name, text) in files {
        let path = root.join(name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("nested package directory");
        }
        std::fs::write(path, text).expect("write source");
    }
    root
}

fn errors(root: &Path) -> Vec<String> {
    varde_cli::package::compile(root, None).expect_err("the package must fail")
}

#[test]
fn declarations_are_visible_across_files() {
    let root = package(&[
        ("main.varde", "fn main() {\n    print(hilsen())\n}\n"),
        ("tekst.varde", "fn hilsen() -> String {\n    \"hei\"\n}\n"),
    ]);
    let wasm = varde_cli::package::compile(&root, None).expect("the package builds");
    assert_eq!(varde_host_mock::run(&wasm).unwrap().log, "hei\n");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn discovery_order_and_output_are_deterministic() {
    let root = package(&[
        ("z.varde", "fn main() {\n    print(verdi())\n}\n"),
        ("a.varde", "fn verdi() -> String {\n    \"fast\"\n}\n"),
    ]);
    let one = varde_cli::package::compile(&root, None).expect("builds");
    let two = varde_cli::package::compile(&root, None).expect("builds again");
    assert_eq!(one, two);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn package_prefixed_imports_are_accepted() {
    let base = package(&[]);
    let root = base.join("pkt");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(
        root.join("main.varde"),
        "import pkt.tekst\nfn main() {\n    print(hilsen())\n}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("tekst.varde"),
        "fn hilsen() -> String {\n    \"prefiks\"\n}\n",
    )
    .unwrap();
    let wasm = varde_cli::package::compile(&root, None).expect("package-prefixed import builds");
    assert_eq!(varde_host_mock::run(&wasm).unwrap().log, "prefiks\n");
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn missing_imports_are_reported() {
    let root = package(&[("main.varde", "import finnes\nfn main() {}\n")]);
    let errors = errors(&root);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("finnes") && e.contains("not found")),
        "{errors:?}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn cyclic_imports_are_reported() {
    let root = package(&[
        ("a.varde", "import b\nfn a() {}\n"),
        ("b.varde", "import a\nfn b() {}\n"),
    ]);
    let errors = errors(&root);
    assert!(errors.iter().any(|e| e.contains("cyclic")), "{errors:?}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn duplicate_definitions_across_files_are_reported() {
    let root = package(&[("a.varde", "fn f() {}\n"), ("b.varde", "fn f() {}\n")]);
    let errors = errors(&root);
    assert!(
        errors.iter().any(|e| e.contains("declared more than once")),
        "{errors:?}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn external_package_imports_are_refused_explicitly() {
    let root = package(&[("main.varde", "import annen.modul\nfn main() {}\n")]);
    let errors = errors(&root);
    assert!(
        errors.iter().any(|e| e.contains("external package import")),
        "{errors:?}"
    );
    std::fs::remove_dir_all(root).unwrap();
}
