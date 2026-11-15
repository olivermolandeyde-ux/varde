// SPDX-License-Identifier: Apache-2.0
//! Prints the IR of `main` for a file (debugging aid).
fn main() {
    let path = std::env::args().nth(1).expect("file");
    let opt = std::env::args().nth(2).is_some();
    let src = std::fs::read_to_string(path).expect("read");
    let m = varde_cli::compile_module(&src, opt).expect("compile");
    for f in &m.funcs {
        if f.export.as_deref() == Some("main") {
            println!("{:?}", f.body);
        }
    }
}
