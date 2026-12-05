// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Debugging aid: prints the log and the live count of a program.
fn main() {
    let src = std::fs::read_to_string(std::env::args().nth(1).expect("file")).expect("read");
    let wasm = varde_cli::compile(&src).expect("compile");
    match varde_host_mock::run(&wasm) {
        Ok(o) => println!("{}live={:?}", o.log, o.live),
        Err(e) => println!("error: {e}"),
    }
}
