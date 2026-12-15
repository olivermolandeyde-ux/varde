// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V13.4: which packages a build uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use varde_cli::registry;
use varde_cli::resolve::{self, Origin, Resolution};
use varde_cli::semver::Version;
use varde_syntax::Lang;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("varde-res-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a package folder; `deps` is the text under `[avhengigheter]`.
fn package(dir: &Path, name: &str, version: &str, deps: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let mut manifest = format!("navn = \"{name}\"\nversjon = \"{version}\"\n");
    if !deps.is_empty() {
        manifest.push_str(&format!("[avhengigheter]\n{deps}\n"));
    }
    std::fs::write(dir.join("varde.pkg"), manifest).unwrap();
    std::fs::write(
        dir.join("lib.varde"),
        format!("fn {name}() -> Int {{ 1 }}\n"),
    )
    .unwrap();
}

/// Publishes `name version` into `register`, from a scratch folder.
fn publish(root: &Path, register: &Path, name: &str, version: &str, deps: &str) {
    let src = root.join(format!("pub-{name}-{version}"));
    package(&src, name, version, deps);
    registry::publish(register, &src).unwrap();
}

fn names(r: &Resolution) -> Vec<String> {
    r.packages
        .iter()
        .map(|p| format!("{} {}", p.name, p.version))
        .collect()
}

fn none() -> BTreeMap<String, Version> {
    BTreeMap::new()
}

fn english(e: &resolve::ResolveError) -> String {
    e.text(Lang::English)
}

#[test]
fn the_highest_fitting_version_is_chosen_and_dependencies_come_first() {
    let root = temp("highest");
    let reg = root.join("reg");
    publish(&root, &reg, "tid", "1.0.0", "");
    publish(&root, &reg, "tid", "1.4.0", "");
    publish(&root, &reg, "tid", "2.0.0", "");
    publish(&root, &reg, "kalender", "1.0.0", "tid = \"^1.0\"");
    publish(&root, &reg, "kalender", "1.1.0", "tid = \"^1.2\"");
    let app = root.join("app");
    package(&app, "app", "0.1.0", "kalender = \"^1.0\"");
    let r = resolve::resolve(&app, Some(&reg), &none()).unwrap();
    assert_eq!(names(&r), ["tid 1.4.0", "kalender 1.1.0", "app 0.1.0"]);
    assert_eq!(r.packages[2].origin, Origin::Root);
    assert_eq!(r.packages[1].dependencies, ["tid"]);
    assert_eq!(r.packages[0].checksum.len(), 64);
    // The same answer every time.
    assert_eq!(
        names(&resolve::resolve(&app, Some(&reg), &none()).unwrap()),
        names(&r)
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_later_requirement_can_lower_an_earlier_choice() {
    // `kalender` would pick tid 1.4.0 on its own, but `app` also needs `<` 1.4 via 1.2.x.
    let root = temp("lower");
    let reg = root.join("reg");
    for v in ["1.2.0", "1.2.5", "1.4.0"] {
        publish(&root, &reg, "tid", v, "");
    }
    publish(&root, &reg, "kalender", "1.0.0", "tid = \"^1.0\"");
    let app = root.join("app");
    package(&app, "app", "0.1.0", "kalender = \"^1.0\"\ntid = \"~1.2\"");
    let r = resolve::resolve(&app, Some(&reg), &none()).unwrap();
    assert_eq!(names(&r), ["tid 1.2.5", "kalender 1.0.0", "app 0.1.0"]);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_locked_version_is_kept_while_it_still_fits() {
    let root = temp("prefer");
    let reg = root.join("reg");
    publish(&root, &reg, "tid", "1.0.0", "");
    publish(&root, &reg, "tid", "1.5.0", "");
    let app = root.join("app");
    package(&app, "app", "0.1.0", "tid = \"^1.0\"");
    let mut prefer = BTreeMap::new();
    prefer.insert("tid".to_string(), Version::parse("1.0.0").unwrap());
    assert_eq!(
        names(&resolve::resolve(&app, Some(&reg), &prefer).unwrap())[0],
        "tid 1.0.0"
    );
    // A locked version that no longer fits is replaced.
    package(&app, "app", "0.1.0", "tid = \"^1.2\"");
    assert_eq!(
        names(&resolve::resolve(&app, Some(&reg), &prefer).unwrap())[0],
        "tid 1.5.0"
    );
    // A locked version that is not in the register is ignored.
    prefer.insert("tid".to_string(), Version::parse("1.3.0").unwrap());
    assert_eq!(
        names(&resolve::resolve(&app, Some(&reg), &prefer).unwrap())[0],
        "tid 1.5.0"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn two_major_versions_of_one_package_are_a_conflict_that_names_both_askers() {
    let root = temp("major");
    let reg = root.join("reg");
    publish(&root, &reg, "tid", "1.0.0", "");
    publish(&root, &reg, "tid", "2.0.0", "");
    publish(&root, &reg, "kalender", "1.0.0", "tid = \"^1.0\"");
    let app = root.join("app");
    package(&app, "app", "0.1.0", "kalender = \"^1.0\"\ntid = \"^2.0\"");
    let e = resolve::resolve(&app, Some(&reg), &none()).unwrap_err();
    let text = english(&e);
    assert!(text.contains("no version of 'tid'"), "{text}");
    assert!(
        text.contains("kalender wants ^1.0.0") && text.contains("app wants ^2.0.0"),
        "{text}"
    );
    assert!(text.contains("1.0.0, 2.0.0"), "{text}");
    assert!(e.text(Lang::Norwegian).contains("ingen versjon av 'tid'"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn missing_packages_registers_and_names_are_reported() {
    let root = temp("missing");
    let reg = root.join("reg");
    std::fs::create_dir_all(&reg).unwrap();
    let app = root.join("app");
    package(&app, "app", "0.1.0", "tid = \"^1.0\"");
    let e = resolve::resolve(&app, Some(&reg), &none()).unwrap_err();
    assert!(
        english(&e).contains("'tid' is not in the register"),
        "{}",
        english(&e)
    );
    assert!(e.text(Lang::Norwegian).contains("finnes ikke i registeret"));
    let e = resolve::resolve(&app, None, &none()).unwrap_err();
    assert!(english(&e).contains("--register"), "{}", english(&e));
    // A requirement nothing in the register fits.
    publish(&root, &reg, "tid", "0.5.0", "");
    let e = resolve::resolve(&app, Some(&reg), &none()).unwrap_err();
    assert!(
        english(&e).contains("the register has 0.5.0"),
        "{}",
        english(&e)
    );
    // A path whose folder holds another package.
    let wrong = root.join("wrong");
    package(&wrong, "app", "0.1.0", "tid = { sti = \"../tid\" }");
    package(&root.join("tid"), "annet", "1.0.0", "");
    let e = resolve::resolve(&wrong, None, &none()).unwrap_err();
    assert!(english(&e).contains("holds 'annet'"), "{}", english(&e));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn path_dependencies_work_without_a_register_and_cycles_are_found() {
    let root = temp("paths");
    let app = root.join("app");
    package(&app, "app", "0.1.0", "tid = { sti = \"../tid\" }");
    package(
        &root.join("tid"),
        "tid",
        "1.0.0",
        "klokke = { sti = \"../klokke\" }",
    );
    package(&root.join("klokke"), "klokke", "0.3.0", "");
    let r = resolve::resolve(&app, None, &none()).unwrap();
    assert_eq!(names(&r), ["klokke 0.3.0", "tid 1.0.0", "app 0.1.0"]);
    assert!(matches!(r.packages[0].origin, Origin::Path(_)));
    // klokke now needs tid back: a circle.
    package(
        &root.join("klokke"),
        "klokke",
        "0.3.0",
        "tid = { sti = \"../tid\" }",
    );
    let e = resolve::resolve(&app, None, &none()).unwrap_err();
    assert!(
        english(&e).contains("in a circle: tid -> klokke -> tid"),
        "{}",
        english(&e)
    );
    // The root cannot be a dependency of its own dependency.
    package(
        &root.join("klokke"),
        "klokke",
        "0.3.0",
        "app = { sti = \"../app\" }",
    );
    let e = resolve::resolve(&app, None, &none()).unwrap_err();
    assert!(
        english(&e).contains("root package") || english(&e).contains("two places"),
        "{}",
        english(&e)
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn one_package_from_two_places_is_refused() {
    let root = temp("twoplaces");
    let reg = root.join("reg");
    publish(&root, &reg, "tid", "1.0.0", "");
    package(&root.join("tid"), "tid", "1.0.0", "");
    let app = root.join("app");
    package(
        &app,
        "app",
        "0.1.0",
        "tid = \"^1.0\"\nkalender = { sti = \"../kalender\" }",
    );
    package(
        &root.join("kalender"),
        "kalender",
        "1.0.0",
        "tid = { sti = \"../tid\" }",
    );
    let e = resolve::resolve(&app, Some(&reg), &none()).unwrap_err();
    assert!(
        english(&e).contains("used from two places"),
        "{}",
        english(&e)
    );
    assert!(e.text(Lang::Norwegian).contains("brukes fra to steder"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_changed_register_file_stops_the_resolution() {
    let root = temp("tamper");
    let reg = root.join("reg");
    publish(&root, &reg, "tid", "1.0.0", "");
    let app = root.join("app");
    package(&app, "app", "0.1.0", "tid = \"^1.0\"");
    std::fs::write(reg.join("tid/1.0.0/lib.varde"), "fn tid() -> Int { 666 }\n").unwrap();
    let e = resolve::resolve(&app, Some(&reg), &none()).unwrap_err();
    assert!(
        english(&e).contains("does not match its checksum"),
        "{}",
        english(&e)
    );
    std::fs::remove_dir_all(&root).ok();
}
