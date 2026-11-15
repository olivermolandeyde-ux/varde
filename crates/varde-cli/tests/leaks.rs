// SPDX-License-Identifier: Apache-2.0
//! Reference counting frees everything (goal 4), except strong cycles,
//! which `weak` breaks (spec §6).

fn live_after_main(src: &str) -> i32 {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let out = varde_host_mock::run(&wasm).unwrap_or_else(|e| panic!("{src}: {e}"));
    out.live.expect("the module reports its live objects")
}

const NODE: &str = "class Node {\n    var navn: String\n    var neste: Node? = nil\n    weak var forrige: Node?\n}\n";

#[test]
fn weak_breaks_cycles() {
    // A strong cycle is never freed: this is what `weak` is for.
    let strong = format!(
        "{NODE}fn main() {{\n    let a = Node(navn: \"a\")\n    let b = Node(navn: \"b\")\n    a.neste = b\n    b.neste = a\n}}\n"
    );
    assert_eq!(live_after_main(&strong), 2);
    let weak = format!(
        "{NODE}fn main() {{\n    let a = Node(navn: \"a\")\n    let b = Node(navn: \"b\")\n    a.neste = b\n    b.forrige = a\n    a.forrige = b\n}}\n"
    );
    assert_eq!(live_after_main(&weak), 0);
}

#[test]
fn no_live_objects_after_main() {
    for src in [
        "fn main() { var s = \"a\"\nfor i in 0..<100 { s = s + \"\\(i)\" } }",
        "struct S { var t: String\nvar n: Int }\nfn main() { var a = S(t: \"x\", n: 1)\nlet b = a\na.t += \"y\"\nlet c = b }",
        "class C { var t: String = \"x\" }\nfn lag() -> C { C() }\nfn main() { let a = lag()\nlet b = a\nb.t = \"y\" }",
        "fn f(s: String) -> String { defer { print(s) }\nreturn s + s }\nfn main() { for c in \"æøå\" { let t = f(s: \"\\(c)\")\nif t == \"øø\" { break } } }",
        // V4 review: dictionaries copied and then changed.
        "struct S { var n: String }\nfn main() { var d: [Int: S] = [1: S(n: \"a\")]\nlet e = d\nd[2] = S(n: \"b\")\nd[1] = nil\nprint(\"\\(e) \\(d)\") }",
        "fn main() { var d: [Int: String] = [:]\nfor i in 0..<5 { d[i % 3] = \"v\\(i)\" }\nlet e = d\nd[7] = \"sju\"\nprint(\"\\(e.antall) \\(d.antall) \\(d.nøkler)\") }",
    ] {
        assert_eq!(live_after_main(src), 0, "{src}");
    }
}
