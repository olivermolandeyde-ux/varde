// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V12.7: `varde profile`.

use varde_cli::profile::{self, Report, Row};
use varde_syntax::Lang;

const SRC: &str = "fn blad(n: Int) -> Int { n + 1 }\nfn tre() -> Int { blad(1) + blad(2) + blad(3) }\nfn rek(n: Int) -> Int {\n    if n == 0 { 0 } else { 1 + rek(n - 1) }\n}\nfn main() {\n    print(\"\\(tre())\")\n    print(\"\\(rek(5))\")\n}\n";

fn row<'a>(report: &'a Report, name: &str) -> &'a Row {
    report
        .rows
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no row {name}: {:?}", report.rows))
}

#[test]
fn counts_calls_exactly_and_instructions_consistently() {
    let report = profile::run(SRC).unwrap();
    assert_eq!(report.log, "9\n5\n");
    assert_eq!(report.trap, None);
    assert_eq!(row(&report, "main").calls, 1);
    assert_eq!(row(&report, "tre").calls, 1);
    assert_eq!(row(&report, "blad").calls, 3);
    assert_eq!(row(&report, "rek").calls, 6);
    // Every instruction belongs to exactly one function.
    let all: u64 = report.rows.iter().map(|r| r.self_instr).sum();
    assert_eq!(all, report.instructions);
    // Everything runs inside `main`, so its total is all instructions, and
    // no total can be larger (a recursive function counted once per
    // activation would be).
    let main = row(&report, "main");
    assert_eq!(main.total_instr, Some(report.instructions));
    for r in &report.rows {
        if let Some(t) = r.total_instr {
            assert!(t >= r.self_instr && t <= report.instructions, "{}", r.name);
        }
    }
    // A function and what it calls: `tre` is at least itself plus `blad`
    // (which also calls the runtime's overflow check, so its total is more
    // than its own instructions).
    let tre = row(&report, "tre");
    let blad = row(&report, "blad");
    assert!(blad.total_instr.unwrap() > blad.self_instr);
    assert!(tre.total_instr.unwrap() >= tre.self_instr + blad.total_instr.unwrap());
    // `rek` is counted once from its outermost call: its total is its own
    // instructions plus the runtime's, far below six times that.
    let rek = row(&report, "rek");
    assert!(rek.total_instr.unwrap() < 3 * rek.self_instr, "{rek:?}");
    // The runtime row comes last and has no total.
    assert_eq!(report.rows.last().unwrap().total_instr, None);
    // Most expensive first.
    let totals: Vec<u64> = report.rows.iter().filter_map(|r| r.total_instr).collect();
    assert!(totals.windows(2).all(|w| w[0] >= w[1]), "{totals:?}");
}

#[test]
fn the_counts_are_the_same_every_time() {
    assert_eq!(profile::run(SRC).unwrap(), profile::run(SRC).unwrap());
}

#[test]
fn a_trap_still_gives_the_counts() {
    let src = "fn hent(i: Int) -> Int {\n    let a = [1, 2, 3]\n    a[i]\n}\nfn main() {\n    print(\"før\")\n    print(\"\\(hent(7))\")\n}\n";
    let report = profile::run(src).unwrap();
    assert!(report.trap.is_some());
    assert_eq!(report.log, "før\n");
    assert_eq!(row(&report, "hent").calls, 1);
    assert_eq!(row(&report, "main").calls, 1);
    assert!(row(&report, "hent").total_instr.unwrap() > 0);
}

#[test]
fn the_table_has_headers_in_both_languages_and_a_top_limit() {
    let report = profile::run(SRC).unwrap();
    let en = profile::render(&report, Lang::English, None);
    assert!(en.starts_with("function"), "{en}");
    assert!(en.contains("(runtime)"), "{en}");
    assert!(en.contains(&format!("instructions in all: {}", report.instructions)));
    let no = profile::render(&report, Lang::Norwegian, Some(1));
    assert!(no.starts_with("funksjon"), "{no}");
    assert!(no.contains("(kjøretid)"), "{no}");
    // One Varde function and the runtime row, a header and a sum.
    assert_eq!(no.lines().count(), 4, "{no}");
}

#[test]
fn the_command_prints_the_program_output_and_the_table() {
    let dir = std::env::temp_dir().join(format!("varde-prof-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.varde");
    std::fs::write(&file, SRC).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args([
            "--lang",
            "no",
            "profile",
            file.to_str().unwrap(),
            "--top",
            "2",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.starts_with("9\n5\nfunksjon"), "{text}");
    let bad = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(["profile", file.to_str().unwrap(), "--top", "x"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    std::fs::write(&file, "fn main( {\n").unwrap();
    let broken = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(["profile", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!broken.status.success());
    std::fs::remove_dir_all(&dir).ok();
}
