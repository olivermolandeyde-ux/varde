#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;
use wast::S;
#[test]
fn show() {
    let src = std::fs::read_to_string("/tmp/scratch.wat").unwrap();
    let forms = wast::parse(&wast::lex(&src).expect("lex")).expect("parse");
    let S::List(items) = &forms[0] else { panic!() };
    let wasm = wat::assemble(&items[1..]).expect("assemble");
    let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
    let module = varde_wasm::decode(bytes).expect("decode");
    for (name, p) in [
        ("raw", varde_aot::lower_unoptimized(&module).unwrap()),
        ("opt", varde_aot::lower(&module).unwrap()),
    ] {
        println!("== {name}");
        for f in &p.functions {
            println!("fn {}", f.index);
            for (i, b) in f.blocks.iter().enumerate() {
                println!(
                    "  b{i}({:?})",
                    b.params.iter().map(|r| r.0).collect::<Vec<_>>()
                );
                for inst in &b.insts {
                    println!(
                        "    {:?} = {:?} {:?}",
                        inst.dst.iter().map(|r| r.0).collect::<Vec<_>>(),
                        inst.op,
                        inst.src.iter().map(|r| r.0).collect::<Vec<_>>()
                    );
                }
                println!("    {:?}", b.term);
            }
        }
    }
}
