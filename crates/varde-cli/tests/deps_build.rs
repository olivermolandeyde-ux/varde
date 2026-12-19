// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V13.6–V13.7: building with dependencies, and the package commands.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("varde-deps-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn manifest(dir: &Path, name: &str, version: &str, deps: &str) {
    let mut text = format!("navn = \"{name}\"\nversjon = \"{version}\"\n");
    if !deps.is_empty() {
        text.push_str(&format!("\n[avhengigheter]\n{deps}\n"));
    }
    write(dir, "varde.pkg", &text);
}

fn varde(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(args)
        .current_dir(dir)
        .env_remove("VARDE_REGISTER")
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

/// A register with `tid` 1.0.0 and 1.1.0 and `kalender` 1.0.0 (needs tid ^1.0).
fn register(root: &Path) -> PathBuf {
    let reg = root.join("reg");
    for (version, body) in [
        ("1.0.0", "fn dobbel(x: Int) -> Int { x * 2 }\n"),
        (
            "1.1.0",
            "fn dobbel(x: Int) -> Int { x * 2 }\nfn tredobbel(x: Int) -> Int { x * 3 }\n",
        ),
    ] {
        let src = root.join(format!("tid-{version}"));
        manifest(&src, "tid", version, "");
        write(&src, "tid.varde", body);
        publish(&src, &reg);
    }
    let src = root.join("kalender-src");
    manifest(&src, "kalender", "1.0.0", "tid = \"^1.0\"");
    write(
        &src,
        "kalender.varde",
        "import tid\nfn dagerIUke() -> Int { dobbel(3) + 1 }\n",
    );
    publish(&src, &reg);
    reg
}

fn publish(src: &Path, reg: &Path) {
    let o = varde(src, &["publish", "--register", reg.to_str().unwrap()]);
    assert!(o.status.success(), "{}", err(&o));
}

fn app(root: &Path, main: &str, deps: &str) -> PathBuf {
    let dir = root.join("app");
    let _ = std::fs::remove_dir_all(&dir);
    manifest(&dir, "app", "0.1.0", deps);
    write(&dir, "main.varde", main);
    dir
}

#[test]
fn a_program_runs_with_two_levels_of_dependencies() {
    let root = temp("run");
    let reg = register(&root);
    let dir = app(
        &root,
        "import kalender\nimport tid.tid\nfn main() {\n    print(\"\\(dagerIUke()) \\(dobbel(21))\")\n}\n",
        "kalender = \"^1.0\"\ntid = \"^1.0\"",
    );
    let o = varde(&dir, &["run", ".", "--register", reg.to_str().unwrap()]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "7 42\n");
    // The lock file now exists and lists both packages.
    let lock = std::fs::read_to_string(dir.join("varde.pakker.lock")).unwrap();
    assert!(lock.contains("pakke kalender 1.0.0 register "), "{lock}");
    assert!(lock.contains("pakke tid 1.1.0 register "), "{lock}");
    // With the lock in place the register can be given by the environment.
    let again = Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(["run", "."])
        .current_dir(&dir)
        .env("VARDE_REGISTER", &reg)
        .output()
        .unwrap();
    assert_eq!(out(&again), "7 42\n");
    // `build` writes the module.
    let b = varde(
        &dir,
        &[
            "build",
            ".",
            "-o",
            "app.wasm",
            "--register",
            reg.to_str().unwrap(),
        ],
    );
    assert!(b.status.success(), "{}", err(&b));
    assert!(
        std::fs::read(dir.join("app.wasm"))
            .unwrap()
            .starts_with(b"\0asm")
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_dependency_that_is_not_declared_cannot_be_imported() {
    let root = temp("undeclared");
    let reg = register(&root);
    // `kalender` is declared, `tid` is not: the import of `tid` is refused.
    let dir = app(
        &root,
        "import tid\nfn main() {\n    print(\"\\(dobbel(1))\")\n}\n",
        "kalender = \"^1.0\"",
    );
    let o = varde(&dir, &["run", ".", "--register", reg.to_str().unwrap()]);
    assert!(!o.status.success());
    assert!(err(&o).contains("tid"), "{}", err(&o));
    // A module a package does not have.
    let dir = app(
        &root,
        "import tid.finnesikke\nfn main() {}\n",
        "tid = \"^1.0\"",
    );
    let o = varde(&dir, &["run", ".", "--register", reg.to_str().unwrap()]);
    assert!(
        err(&o).contains("has no module 'finnesikke'"),
        "{}",
        err(&o)
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_dependency_cannot_ask_for_rights() {
    let root = temp("rights");
    let reg = root.join("reg");
    for (name, body) in [
        ("snill", "fn hei() -> Int { 1 }\n"),
        ("app_dep", "app Ond {\n    uses logg: Log\n}\n"),
        ("tjenesten", "service Tjen {\n}\n"),
    ] {
        let src = root.join(format!("{name}-src"));
        manifest(&src, name, "1.0.0", "");
        write(&src, "a.varde", body);
        publish(&src, &reg);
    }
    for name in ["app_dep", "tjenesten"] {
        let dir = app(&root, "fn main() {}\n", &format!("{name} = \"^1.0\""));
        let o = varde(&dir, &["build", ".", "--register", reg.to_str().unwrap()]);
        assert!(!o.status.success(), "{name}");
        assert!(
            err(&o).contains("only the root package may"),
            "{name}: {}",
            err(&o)
        );
    }
    // A harmless dependency is fine.
    let dir = app(&root, "fn main() {}\n", "snill = \"^1.0\"");
    assert!(
        varde(&dir, &["build", ".", "--register", reg.to_str().unwrap()])
            .status
            .success()
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn two_packages_with_the_same_name_of_a_function_are_refused() {
    let root = temp("clash");
    let reg = root.join("reg");
    for (name, body) in [
        ("en", "fn felles() -> Int { 1 }\n"),
        ("to", "fn felles() -> Int { 2 }\n"),
    ] {
        let src = root.join(format!("{name}-src"));
        manifest(&src, name, "1.0.0", "");
        write(&src, "a.varde", body);
        publish(&src, &reg);
    }
    let dir = app(&root, "fn main() {}\n", "en = \"^1.0\"\nto = \"^1.0\"");
    let o = varde(&dir, &["build", ".", "--register", reg.to_str().unwrap()]);
    assert!(!o.status.success());
    let e = err(&o);
    assert!(
        e.contains("'felles' is declared in both 'en' and 'to'"),
        "{e}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_type_error_in_a_dependency_names_its_file() {
    let root = temp("typeerr");
    let reg = root.join("reg");
    let src = root.join("daarlig-src");
    manifest(&src, "daarlig", "1.0.0", "");
    write(
        &src,
        "d.varde",
        "fn tull() -> Int {\n    \"ikke et tall\"\n}\n",
    );
    publish(&src, &reg);
    let dir = app(&root, "fn main() {}\n", "daarlig = \"^1.0\"");
    let o = varde(&dir, &["build", ".", "--register", reg.to_str().unwrap()]);
    assert!(!o.status.success());
    let e = err(&o);
    assert!(e.contains("daarlig/1.0.0/d.varde:2:"), "{e}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn install_update_locked_and_tampering() {
    let root = temp("lock");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    let dir = app(
        &root,
        "import tid\nfn main() {\n    print(\"\\(dobbel(4))\")\n}\n",
        "tid = \"^1.0\"",
    );
    // Locking at 1.0.0 by publishing 1.1.0 only afterwards: start from a fresh register view.
    let o = varde(&dir, &["install", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("tid 1.1.0 (register)"), "{}", out(&o));
    assert!(out(&o).contains("app 0.1.0 (root)"), "{}", out(&o));
    let locked = varde(&dir, &["build", ".", "--locked", "--register", r]);
    assert!(locked.status.success(), "{}", err(&locked));

    // A newer version does not move the build; `update` does.
    let src = root.join("tid-1.2.0");
    manifest(&src, "tid", "1.2.0", "");
    write(&src, "tid.varde", "fn dobbel(x: Int) -> Int { x + x }\n");
    publish(&src, &reg);
    let o = varde(&dir, &["install", "--register", r]);
    assert!(out(&o).contains("tid 1.1.0"), "{}", out(&o));
    let o = varde(&dir, &["update", "tid", "--register", r]);
    assert!(out(&o).contains("tid 1.2.0"), "{}", out(&o));
    assert!(
        std::fs::read_to_string(dir.join("varde.pakker.lock"))
            .unwrap()
            .contains("tid 1.2.0")
    );

    // --locked refuses a manifest that no longer matches the lock.
    manifest(&dir, "app", "0.1.0", "tid = \"=1.0.0\"");
    let o = varde(&dir, &["build", ".", "--locked", "--register", r]);
    assert!(!o.status.success());
    assert!(err(&o).contains("is out of date"), "{}", err(&o));
    // Norwegian.
    let o = varde(
        &dir,
        &["--lang", "no", "build", ".", "--locked", "--register", r],
    );
    assert!(err(&o).contains("er utdatert"), "{}", err(&o));
    manifest(&dir, "app", "0.1.0", "tid = \"^1.0\"");

    // A file changed in the register under the same version stops the build.
    std::fs::write(
        reg.join("tid/1.2.0/tid.varde"),
        "fn dobbel(x: Int) -> Int { 0 }\n",
    )
    .unwrap();
    let o = varde(&dir, &["build", ".", "--register", r]);
    assert!(!o.status.success());
    assert!(
        err(&o).contains("does not match its checksum"),
        "{}",
        err(&o)
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn add_edits_the_manifest_and_keeps_it_when_the_add_fails() {
    let root = temp("add");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    let dir = app(&root, "fn main() {}\n", "");
    write(
        &dir,
        "varde.pkg",
        "# min pakke\nnavn = \"app\"\nversjon = \"0.1.0\"\n",
    );
    let o = varde(&dir, &["add", "tid", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    let text = std::fs::read_to_string(dir.join("varde.pkg")).unwrap();
    assert!(text.starts_with("# min pakke\n"), "{text}");
    assert!(text.contains("[avhengigheter]\ntid = \"^1.1.0\""), "{text}");
    let o = varde(&dir, &["add", "kalender", "^1.0", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        std::fs::read_to_string(dir.join("varde.pkg"))
            .unwrap()
            .contains("kalender = \"^1.0\"")
    );
    // Already there; unknown package; a path.
    assert!(err(&varde(&dir, &["add", "tid", "--register", r])).contains("already a dependency"));
    let before = std::fs::read_to_string(dir.join("varde.pkg")).unwrap();
    let o = varde(&dir, &["add", "finnesikke", "--register", r]);
    assert!(err(&o).contains("not in the register"), "{}", err(&o));
    let o = varde(&dir, &["add", "finnes", "^3.0", "--register", r]);
    assert!(!o.status.success());
    assert_eq!(
        std::fs::read_to_string(dir.join("varde.pkg")).unwrap(),
        before
    );
    let local = root.join("lokal");
    manifest(&local, "lokal", "0.2.0", "");
    write(&local, "l.varde", "fn lokalt() -> Int { 5 }\n");
    let o = varde(
        &dir,
        &["add", "lokal", "--path", "../lokal", "--register", r],
    );
    assert!(o.status.success(), "{}", err(&o));
    let tree = varde(&dir, &["tree", "--register", r]);
    let shown = out(&tree);
    assert!(
        shown.contains("app 0.1.0\n  kalender 1.0.0\n  lokal 0.2.0\n  tid 1.1.0\n"),
        "{shown}"
    );
    assert!(
        shown.contains("kalender 1.0.0 [register]\n  tid 1.1.0\n"),
        "{shown}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_path_dependency_edited_in_place_is_noticed_until_update() {
    let root = temp("inplace");
    let dir = app(
        &root,
        "import lokal\nfn main() {\n    print(\"\\(femten())\")\n}\n",
        "lokal = { sti = \"../lokal\" }",
    );
    let local = root.join("lokal");
    manifest(&local, "lokal", "0.2.0", "");
    write(&local, "l.varde", "fn femten() -> Int { 15 }\n");
    let o = varde(&dir, &["run", "."]);
    assert_eq!(out(&o), "15\n", "{}", err(&o));
    write(&local, "l.varde", "fn femten() -> Int { 16 }\n");
    let o = varde(&dir, &["run", "."]);
    assert!(!o.status.success());
    assert!(
        err(&o).contains("lokal 0.2.0 has changed since it was locked"),
        "{}",
        err(&o)
    );
    assert!(err(&o).contains("varde update lokal"), "{}", err(&o));
    let o = varde(&dir, &["--lang", "no", "run", "."]);
    assert!(
        err(&o).contains("er endret siden den ble låst"),
        "{}",
        err(&o)
    );
    // `update` accepts the change and the build runs again.
    assert!(varde(&dir, &["update", "lokal"]).status.success());
    assert_eq!(out(&varde(&dir, &["run", "."])), "16\n");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn messages_come_in_norwegian_and_a_misspelt_register_is_an_error() {
    let root = temp("norsk");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    // The checksum, the rights and the clash.
    let dir = app(&root, "fn main() {}\n", "tid = \"^1.0\"");
    std::fs::write(
        reg.join("tid/1.1.0/tid.varde"),
        "fn dobbel(x: Int) -> Int { 0 }\n",
    )
    .unwrap();
    let o = varde(&dir, &["--lang", "no", "build", ".", "--register", r]);
    assert!(
        err(&o).contains("stemmer ikke med sjekksummen"),
        "{}",
        err(&o)
    );
    let src = root.join("tid-1.1.0");
    let o = varde(&src, &["--lang", "no", "publish", "--register", r]);
    assert!(
        err(&o).contains("finnes allerede i registeret"),
        "{}",
        err(&o)
    );
    let o = varde(&src, &["--lang", "no", "publish"]);
    assert!(
        err(&o).contains("publish trenger et register"),
        "{}",
        err(&o)
    );
    // A register folder that is not there.
    let o = varde(&dir, &["install", "--register", "/finnes/ikke/zz"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("does not exist"), "{}", err(&o));
    let o = varde(
        &dir,
        &["--lang", "no", "install", "--register", "/finnes/ikke/zz"],
    );
    assert!(err(&o).contains("finnes ikke"), "{}", err(&o));
    let rights = root.join("rights-reg");
    let bad = root.join("ond-src");
    manifest(&bad, "ond", "1.0.0", "");
    write(&bad, "a.varde", "app Ond {\n    uses logg: Log\n}\n");
    publish(&bad, &rights);
    let dir = app(&root, "fn main() {}\n", "ond = \"^1.0\"");
    let o = varde(
        &dir,
        &[
            "--lang",
            "no",
            "build",
            ".",
            "--register",
            rights.to_str().unwrap(),
        ],
    );
    assert!(err(&o).contains("bare rotpakken kan det"), "{}", err(&o));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn tree_only_looks_and_a_dependency_cannot_take_a_standard_library_name() {
    let root = temp("tree");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    let dir = app(&root, "fn main() {}\n", "tid = \"^1.0\"");
    let o = varde(&dir, &["tree", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        !dir.join("varde.pakker.lock").exists(),
        "tree must not write the lock file"
    );
    assert!(varde(&dir, &["install", "--register", r]).status.success());
    assert!(dir.join("varde.pakker.lock").exists());
    // `tindr` and `varde` are the standard library's roots.
    for name in ["tindr", "varde"] {
        let bad = root.join(format!("{name}-src"));
        write(
            &bad,
            "varde.pkg",
            &format!("navn = \"{name}\"\nversjon = \"1.0.0\"\n"),
        );
        write(&bad, "a.varde", "fn a() {}\n");
        let o = varde(&bad, &["publish", "--register", r]);
        assert!(!o.status.success(), "{name}");
        assert!(
            err(&o).contains("not a package name"),
            "{name}: {}",
            err(&o)
        );
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_package_without_dependencies_builds_with_locked() {
    let root = temp("locked-none");
    let dir = app(&root, "fn main() {\n    print(\"hei\")\n}\n", "");
    let o = varde(&dir, &["run", "--locked", "."]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "hei\n");
    assert!(!dir.join("varde.pakker.lock").exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn update_without_names_moves_every_package() {
    let root = temp("update-all");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    let dir = app(&root, "fn main() {}\n", "tid = \"^1.0\"");
    // Lock `tid` at 1.0.0 by hand, then let 1.1.0 be the highest.
    let lock = std::fs::read_to_string({
        assert!(varde(&dir, &["install", "--register", r]).status.success());
        dir.join("varde.pakker.lock")
    })
    .unwrap();
    let old = lock.replace("tid 1.1.0", "tid 1.0.0");
    assert_ne!(old, lock);
    // The sum of 1.0.0 is in the register's own file.
    let sum = std::fs::read_to_string(reg.join("tid/1.0.0/SHA256")).unwrap();
    let line = old
        .lines()
        .find(|l| l.contains("tid 1.0.0"))
        .unwrap()
        .to_string();
    let fixed = format!("pakke tid 1.0.0 register {}\n", sum.trim());
    std::fs::write(
        dir.join("varde.pakker.lock"),
        old.replace(&line, fixed.trim_end()),
    )
    .unwrap();
    // `install` keeps it, `update` with no names moves it.
    assert!(varde(&dir, &["install", "--register", r]).status.success());
    let kept = std::fs::read_to_string(dir.join("varde.pakker.lock")).unwrap();
    assert!(kept.contains("tid 1.0.0"), "{kept}");
    assert!(varde(&dir, &["update", "--register", r]).status.success());
    let moved = std::fs::read_to_string(dir.join("varde.pakker.lock")).unwrap();
    assert!(moved.contains("tid 1.1.0"), "{moved}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn constants_and_types_clash_between_packages_and_a_dependency_may_not_hold_a_compiler_unit() {
    let root = temp("clash2");
    let reg = root.join("reg");
    for (name, body) in [
        (
            "en",
            "const FELLES = 1\nstruct Punkt {\n    let x: Int\n}\n",
        ),
        (
            "to",
            "const FELLES = 2\nstruct Punkt {\n    let y: Int\n}\n",
        ),
    ] {
        let src = root.join(format!("{name}-src"));
        manifest(&src, name, "1.0.0", "");
        write(&src, "a.varde", body);
        publish(&src, &reg);
    }
    let dir = app(&root, "fn main() {}\n", "en = \"^1.0\"\nto = \"^1.0\"");
    let o = varde(&dir, &["build", ".", "--register", reg.to_str().unwrap()]);
    assert!(!o.status.success());
    let e = err(&o);
    assert!(
        e.contains("'FELLES' is declared in both 'en' and 'to'"),
        "{e}"
    );
    assert!(
        e.contains("'Punkt' is declared in both 'en' and 'to'"),
        "{e}"
    );
    // A compiler unit in a dependency gets the same refusal as an app.
    let src = root.join("kompilator-src");
    manifest(&src, "kk", "1.0.0", "");
    write(
        &src,
        "k.varde",
        "compiler K {\n    fn kompilere(kilde: String) -> [UInt8] {\n        return []\n    }\n}\n",
    );
    publish(&src, &reg);
    let dir = app(&root, "fn main() {}\n", "kk = \"^1.0\"");
    let o = varde(&dir, &["build", ".", "--register", reg.to_str().unwrap()]);
    assert!(!o.status.success());
    assert!(err(&o).contains("declares the compiler 'K'"), "{}", err(&o));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn only_the_root_may_hold_an_app_and_only_the_named_package_moves_on_update() {
    let root = temp("rootapp");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    // The root declares an app and still depends on a package.
    let dir = app(
        &root,
        "import tid\napp Min {\n    @tilstand var antall = 0\n    vis {\n        Tekst(\"\\(dobbel(antall))\")\n    }\n}\n",
        "tid = \"^1.0\"\nkalender = \"^1.0\"",
    );
    assert!(varde(&dir, &["install", "--register", r]).status.success());
    let o = varde(&dir, &["build", ".", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    // Lock both at their oldest tid, publish a newer kalender and tid, update only kalender.
    let lock_path = dir.join("varde.pakker.lock");
    let sum = |name: &str, version: &str| {
        std::fs::read_to_string(reg.join(name).join(version).join("SHA256"))
            .unwrap()
            .trim()
            .to_string()
    };
    let old = format!(
        "pakke kalender 1.0.0 register {}\npakke tid 1.0.0 register {}\n",
        sum("kalender", "1.0.0"),
        sum("tid", "1.0.0")
    );
    std::fs::write(&lock_path, old).unwrap();
    let src = root.join("kalender-2");
    manifest(&src, "kalender", "1.0.1", "tid = \"^1.0\"");
    write(
        &src,
        "kalender.varde",
        "import tid\nfn dagerIUke() -> Int { dobbel(3) + 2 }\n",
    );
    publish(&src, &reg);
    let o = varde(&dir, &["update", "kalender", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    let after = std::fs::read_to_string(&lock_path).unwrap();
    assert!(after.contains("kalender 1.0.1"), "{after}");
    assert!(after.contains("tid 1.0.0"), "tid must not move: {after}");
    // An unknown name is an error in both languages and changes nothing.
    let o = varde(&dir, &["update", "finnesikke", "--register", r]);
    assert!(!o.status.success());
    assert!(err(&o).contains("nothing to update"), "{}", err(&o));
    let o = varde(
        &dir,
        &["--lang", "no", "update", "finnesikke", "--register", r],
    );
    assert!(err(&o).contains("ingenting å oppdatere"), "{}", err(&o));
    assert_eq!(std::fs::read_to_string(&lock_path).unwrap(), after);
    // `--register` needs a folder, not another option.
    let o = varde(&dir, &["install", "--register", "--locked"]);
    assert!(!o.status.success());
    assert!(err(&o).contains("usage: varde"), "{}", err(&o));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn add_creates_the_dependencies_header_and_tree_lists_the_root_first() {
    let root = temp("addhead");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    let dir = app(&root, "fn main() {}\n", "");
    let before = std::fs::read_to_string(dir.join("varde.pkg")).unwrap();
    assert!(!before.contains("[avhengigheter]"));
    let o = varde(&dir, &["add", "tid", "^1.0", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    let after = std::fs::read_to_string(dir.join("varde.pkg")).unwrap();
    assert!(after.contains("[avhengigheter]\ntid = \"^1.0\""), "{after}");
    let shown = out(&varde(&dir, &["tree", "--register", r]));
    assert!(shown.starts_with("app 0.1.0\n"), "{shown}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn modules_in_folders_and_local_names_that_shadow_a_dependency() {
    let root = temp("modules");
    let reg = register(&root);
    let r = reg.to_str().unwrap();
    // A dependency with a module in a subfolder is imported as `pakke.modul`.
    let src = root.join("sub-src");
    manifest(&src, "sub", "1.0.0", "");
    write(&src, "mappe/inne.varde", "fn inne() -> Int { 9 }\n");
    publish(&src, &reg);
    let dir = app(
        &root,
        "import sub.inne\nfn main() {\n    print(\"\\(inne())\")\n}\n",
        "sub = \"^1.0\"",
    );
    let o = varde(&dir, &["run", ".", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "9\n");
    // A local module with the name of a dependency is the local module.
    let dir = app(
        &root,
        "import tid\nfn main() {\n    print(\"\\(lokal())\")\n}\n",
        "tid = \"^1.0\"",
    );
    write(&dir, "tid.varde", "fn lokal() -> Int { 77 }\n");
    let o = varde(&dir, &["run", ".", "--register", r]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "77\n");
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_linked_source_file_is_not_compiled() {
    let root = temp("linkfile");
    let dir = app(&root, "fn main() {\n    print(\"hei\")\n}\n", "");
    let hidden = root.join("skjult.varde");
    std::fs::write(&hidden, "fn skjult() -> Int { 1 }\nfn main() {}\n").unwrap();
    std::os::unix::fs::symlink(&hidden, dir.join("lenke.varde")).unwrap();
    let o = varde(&dir, &["run", "."]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&o), "hei\n");
    std::fs::remove_dir_all(&root).ok();
}
