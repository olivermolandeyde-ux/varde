// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1: Varde can write raw bytes, which a compiler needs for WASM output.

use varde_host_mock::host::{App, Handle};

const WRITER: &str = "app Skriver {
    uses filer: Files
    @tilstand var status = \"?\"
    vis {
        Kolonne {
            Tekst(status)
            Knapp(\"Skriv\") { await skriv() }
        }
    }
    async fn skriv() {
        do {
            let mappe = filer.mappe(navn: \"bytes\")
            let fil = try await mappe.opprett(\"ut.bin\")
            try await fil.skrivBytes([0, 255, 1, 128, 65])
            status = \"ok\"
        } catch {
            status = \"feil\"
        }
    }
}
";

#[test]
fn writes_arbitrary_bytes_to_a_file() {
    let wasm = varde_cli::compile(WRITER).unwrap_or_else(|e| panic!("{e:?}"));
    let mut app = App::load(&wasm, true, &[Handle::Files]).expect("loads");
    app.start().expect("starts");
    app.press("Skriv").expect("press");
    assert_eq!(app.pending_ops(), 1);
    app.settle().expect("settles");
    assert!(app.tree().contains("Tekst \"ok\""), "{}", app.tree());
    let path = app.files_path().join("bytes/ut.bin");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(bytes, vec![0, 255, 1, 128, 65]);
}

#[test]
fn an_empty_byte_list_writes_an_empty_file() {
    let src = WRITER.replace("[0, 255, 1, 128, 65]", "[]");
    let wasm = varde_cli::compile(&src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut app = App::load(&wasm, true, &[Handle::Files]).expect("loads");
    app.start().expect("starts");
    app.press("Skriv").expect("press");
    app.settle().expect("settles");
    let path = app.files_path().join("bytes/ut.bin");
    assert_eq!(std::fs::read(&path).expect("file exists"), Vec::<u8>::new());
}
