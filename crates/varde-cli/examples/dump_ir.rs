// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Debugging aid: `dump_ir FILE [opt|run|run-opt]` prints the IR of
//! `main`, or runs the module built without (or with) the optimiser.
fn main() {
    let path = std::env::args().nth(1).expect("file");
    let mode = std::env::args().nth(2).unwrap_or_default();
    let src = std::fs::read_to_string(path).expect("read");
    let opt = mode == "opt" || mode == "run-opt";
    let m = varde_cli::compile_module(&src, opt).expect("compile");
    if mode.starts_with("run") {
        match varde_host_mock::run(&varde_wasmgen::emit(&m)) {
            Ok(o) => print!("{}", o.log),
            Err(e) => println!("error: {e}"),
        }
        return;
    }
    for f in &m.funcs {
        if f.export.as_deref() == Some("main")
            || std::env::var("FN").is_ok_and(|n| f.name.starts_with(&n))
        {
            println!("{}: {:?}", f.name, f.body);
        }
    }
}
