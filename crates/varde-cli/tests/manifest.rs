// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V13.2: `varde.pkg`.

use varde_cli::manifest::{self, Dependency, Manifest, Source};
use varde_cli::semver::{Requirement, Version};
use varde_syntax::Lang;

const GOOD: &str = "# en pakke\nnavn = \"dato\"\nversjon = \"1.2.0\"  # første\n\n[avhengigheter]\nkalender = \"^1.0\"\ntid = { sti = \"../tid\" }\n";

#[test]
fn a_manifest_is_read_and_written_back_the_same() {
    let m = manifest::parse(GOOD).unwrap();
    assert_eq!(m.name, "dato");
    assert_eq!(m.version, Version::parse("1.2.0").unwrap());
    assert_eq!(
        m.dependencies,
        [
            Dependency {
                name: "kalender".into(),
                source: Source::Register(Requirement::parse("^1.0").unwrap()),
            },
            Dependency {
                name: "tid".into(),
                source: Source::Path("../tid".into()),
            },
        ]
    );
    let text = manifest::write(&m);
    assert_eq!(manifest::parse(&text).unwrap(), m);
    // The writer's text is stable: writing what it read gives the same text.
    assert_eq!(manifest::write(&manifest::parse(&text).unwrap()), text);
}

#[test]
fn the_english_words_mean_the_same() {
    let m = manifest::parse(
        "name = \"a\"\nversion = \"0.1.0\"\n[dependencies]\nb = { path = \"x\" }\n",
    )
    .unwrap();
    assert_eq!(m.name, "a");
    assert_eq!(m.dependencies[0].source, Source::Path("x".into()));
}

#[test]
fn a_bad_manifest_names_the_line_in_both_languages() {
    let cases = [
        ("versjon = \"1.0.0\"\n", 0, "no 'navn'", "mangler 'navn'"),
        ("navn = \"a\"\n", 0, "no 'versjon'", "mangler 'versjon'"),
        (
            "navn = \"A\"\nversjon = \"1.0.0\"\n",
            1,
            "not a package name",
            "ikke et pakkenavn",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0\"\n",
            2,
            "not a version",
            "ikke en versjon",
        ),
        (
            "navn = \"a\"\nnavn = \"b\"\nversjon = \"1.0.0\"\n",
            2,
            "set twice",
            "står to ganger",
        ),
        (
            "navn = a\nversjon = \"1.0.0\"\n",
            1,
            "string in quotes",
            "anførselstegn",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\nfarge = \"rød\"\n",
            3,
            "unknown key 'farge'",
            "ukjent nøkkel 'farge'",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\n[tull]\n",
            3,
            "unknown section",
            "ukjent seksjon",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\nb = \"^x\"\n",
            4,
            "not a version requirement",
            "ikke et versjonskrav",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\nb = \"1\"\nb = \"2\"\n",
            5,
            "listed twice",
            "står to ganger",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\nB = \"1\"\n",
            4,
            "not a package name",
            "ikke et pakkenavn",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\na = \"1\"\n",
            0,
            "depends on itself",
            "avhenger av seg selv",
        ),
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\nb = { git = \"x\" }\n",
            4,
            "requirement",
            "krav",
        ),
        ("navn \"a\"\n", 1, "key = value", "nøkkel = verdi"),
    ];
    for (text, line, en, no) in cases {
        let e = manifest::parse(text).unwrap_err();
        assert_eq!(e.line, line, "{text:?}: {e:?}");
        assert!(
            e.text(Lang::English).contains(en),
            "{text:?}: {}",
            e.text(Lang::English)
        );
        assert!(
            e.text(Lang::Norwegian).contains(no),
            "{text:?}: {}",
            e.text(Lang::Norwegian)
        );
        if line > 0 {
            assert!(e.text(Lang::English).starts_with(&format!("line {line}:")));
            assert!(
                e.text(Lang::Norwegian)
                    .starts_with(&format!("linje {line}:"))
            );
        }
    }
}

#[test]
fn package_names_follow_the_import_rules() {
    for ok in ["a", "dato", "a1", "ny_pakke"] {
        assert!(manifest::valid_name(ok), "{ok}");
    }
    for bad in [
        "",
        "1a",
        "_a",
        "Dato",
        "a-b",
        "a b",
        "å",
        "a/b",
        "a.b",
        "..",
        "a\\b",
        "../x",
        "tindr",
        "varde",
        &"a".repeat(65),
    ] {
        assert!(!manifest::valid_name(bad), "{bad}");
    }
    let m = Manifest {
        name: "a".into(),
        version: Version::parse("0.0.1").unwrap(),
        dependencies: vec![],
    };
    assert_eq!(manifest::write(&m), "navn = \"a\"\nversjon = \"0.0.1\"\n");
}

#[test]
fn a_hash_inside_quotes_is_text_and_a_backslash_path_is_refused() {
    let m = manifest::parse(
        "navn = \"a\"\nversjon = \"1.0.0\" # kommentar\n[avhengigheter]\nb = { sti = \"../li#b\" }  # også kommentar\n",
    )
    .unwrap();
    assert_eq!(m.dependencies[0].source, Source::Path("../li#b".into()));
    let e = manifest::parse(
        "navn = \"a\"\nversjon = \"1.0.0\"\n[avhengigheter]\nb = { sti = \"..\\\\lib\" }\n",
    )
    .unwrap_err();
    assert_eq!(e.line, 4);
}

#[test]
fn odd_manifests_are_refused_with_the_line() {
    let head = "navn = \"a\"\nversjon = \"1.0.0\"\n";
    for (text, line) in [
        (
            "navn = \"a\"\nversjon = \"1.0.0\"\nversjon = \"1.0.1\"\n".to_string(),
            3,
        ),
        ("navn = \"a\" junk\nversjon = \"1.0.0\"\n".to_string(), 1),
        (format!("{head}[avhengigheter]\nb = {{ sti = \"\" }}\n"), 4),
        (format!("{head}[avhengigheter]\nb = \"1.0\" junk\n"), 4),
        (
            format!("{head}[avhengigheter]\nb = \"^1.0\"\nb = \"^2.0\"\n"),
            5,
        ),
    ] {
        let e = manifest::parse(&text).unwrap_err();
        assert_eq!(e.line, line, "{text:?}: {}", e.english);
    }
    // Spaces around a requirement are not part of it.
    let m = manifest::parse(&format!("{head}[avhengigheter]\nb = \" ^1.0 \"\n")).unwrap();
    assert_eq!(
        m.dependencies[0].source,
        Source::Register(Requirement::parse("^1.0").unwrap())
    );
    assert_eq!(
        Requirement::parse(" ^1.0 ").unwrap(),
        Requirement::parse("^1.0").unwrap()
    );
}
