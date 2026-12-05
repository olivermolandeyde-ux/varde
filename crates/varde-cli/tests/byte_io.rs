// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1: raw byte reads and the UTF-8 boundary between bytes and String.

use varde_host_mock::host::{App, Handle};

const READER: &str = "app Leser {
    uses filer: Files
    @tilstand var status = \"?\"
    vis {
        Kolonne {
            Tekst(status)
            Knapp(\"Lag\") { await lag() }
            Knapp(\"Les\") { await les() }
            Knapp(\"Tekst\") { await tekst() }
            Knapp(\"Ugyldig\") { await ugyldig() }
        }
    }
    async fn lag() {
        do {
            let mappe = filer.mappe(navn: \"raw\")
            let fil = try await mappe.opprett(\"data.bin\")
            try await fil.skrivBytes([0, 255, 1, 128, 65, 195, 166])
            status = \"laget\"
        } catch { status = \"feil\" }
    }
    async fn les() {
        do {
            let mappe = filer.mappe(navn: \"raw\")
            let fil = try await mappe.åpne(\"data.bin\")
            let b = try await fil.lesBytes(forskyvning: 0, antall: 7)
            status = \"\\(b.antall)\"
        } catch { status = \"feil\" }
    }
    async fn tekst() {
        do {
            let mappe = filer.mappe(navn: \"raw\")
            let fil = try await mappe.åpne(\"data.bin\")
            let b = try await fil.lesBytes(forskyvning: 5, antall: 2)
            status = String.fraBytes(b) ?? \"nil\"
        } catch { status = \"feil\" }
    }
    async fn ugyldig() {
        do {
            let mappe = filer.mappe(navn: \"raw\")
            let fil = try await mappe.opprett(\"bad.bin\")
            try await fil.skrivBytes([195, 40])
            let b = try await fil.lesBytes(forskyvning: 0, antall: 2)
            status = String.fraBytes(b) ?? \"nil\"
        } catch { status = \"feil\" }
    }
}
";

fn app(src: &str) -> App {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut app = App::load(&wasm, true, &[Handle::Files]).expect("loads");
    app.start().expect("starts");
    app
}

fn press(app: &mut App, title: &str) -> String {
    app.press(title).expect("press");
    assert_eq!(app.pending_ops(), 1, "one host operation after {title}");
    app.settle().expect("settles");
    app.tree()
        .lines()
        .nth(1)
        .unwrap()
        .trim()
        .strip_prefix("Tekst \"")
        .and_then(|s| s.strip_suffix('"'))
        .unwrap()
        .to_string()
}

#[test]
fn reads_raw_bytes_including_nul_and_invalid_utf8() {
    let mut app = app(READER);
    assert_eq!(press(&mut app, "Lag"), "laget");
    assert_eq!(press(&mut app, "Les"), "7");
    let path = app.files_path().join("raw/data.bin");
    assert_eq!(
        std::fs::read(path).expect("file exists"),
        vec![0, 255, 1, 128, 65, 195, 166]
    );
}

#[test]
fn decodes_valid_utf8_from_raw_bytes() {
    let mut app = app(READER);
    assert_eq!(press(&mut app, "Lag"), "laget");
    assert_eq!(press(&mut app, "Tekst"), "æ");
}

#[test]
fn rejects_invalid_utf8_and_keeps_it_as_bytes() {
    let mut app = app(READER);
    assert_eq!(press(&mut app, "Ugyldig"), "nil");
    assert_eq!(
        std::fs::read(app.files_path().join("raw/bad.bin")).expect("file exists"),
        vec![195, 40]
    );
}

#[test]
fn reads_an_empty_file_as_an_empty_array() {
    let src = READER.replace("[0, 255, 1, 128, 65, 195, 166]", "[]");
    let mut app = app(&src);
    assert_eq!(press(&mut app, "Lag"), "laget");
    assert_eq!(press(&mut app, "Les"), "0");
}
