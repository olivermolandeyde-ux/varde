// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The contract files in `api/` are well-formed and agree with `varde-rt`.

use std::collections::HashSet;
use varde_syntax::vapi::{Api, ApiType, Mode, parse_vapi};

fn apis() -> Vec<(String, Api)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api");
    let mut apis = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "vapi") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let src = std::fs::read_to_string(&path).unwrap();
            let api = parse_vapi(&src).unwrap_or_else(|d| panic!("{}", d.render(&name, &src)));
            apis.push((name, api));
        }
    }
    apis
}

#[test]
fn all_api_files_parse() {
    let apis = apis();
    let files: HashSet<&str> = apis.iter().map(|(n, _)| n.as_str()).collect();
    for needed in [
        "log.vapi",
        "time.vapi",
        "files.vapi",
        "net.vapi",
        "ui.vapi",
        "gate.vapi",
        "core.vapi",
        "media.vapi",
    ] {
        assert!(files.contains(needed), "missing api/{needed}");
    }
    let mut names = HashSet::new();
    for (file, api) in &apis {
        assert_eq!(api.version, varde_rt::CONTRACT_VERSION, "{file}");
        assert_eq!(api.module, varde_rt::HOST_MODULE, "{file}");
        for f in &api.fns {
            assert!(
                names.insert(f.name.clone()),
                "{} is declared in two files",
                f.name
            );
            // Goal 1: nothing can be done without a handle.
            assert!(
                matches!(f.params[0].1, ApiType::Handle(_)),
                "{file}: {}",
                f.name
            );
        }
    }
    assert!(
        names.len() >= 25,
        "contract has only {} functions",
        names.len()
    );
}

#[test]
fn runtime_constants_match_the_contract() {
    let apis = apis();
    let log = &apis.iter().find(|(n, _)| n == "log.vapi").unwrap().1;
    let write = log
        .fns
        .iter()
        .find(|f| f.name == varde_rt::LOG_WRITE)
        .unwrap();
    assert_eq!(write.mode, Mode::Sync);
    let types: Vec<&ApiType> = write.params.iter().map(|p| &p.1).collect();
    assert_eq!(
        types,
        [&ApiType::Handle("Log".into()), &ApiType::I32, &ApiType::I32]
    );
    assert_eq!(write.ret, None);
}

#[test]
fn bad_contracts_are_rejected() {
    let head = "contract 0.2\nmodule tindr\n";
    let err = |body: &str| parse_vapi(&format!("{head}{body}")).unwrap_err().message;
    assert!(err("fn read(ptr: i32)").contains("must take a handle"));
    assert!(err("fn read()").contains("must take a handle"));
    assert!(err("fn read(f: File)").contains("unknown type 'File'"));
    assert!(err("handle A\nhandle A").contains("declared twice"));
    assert!(err("handle A\nfn f(a: A)\nfn f(a: A)").contains("declared twice"));
    assert!(err("handle A fn f(a: A)").contains("line break"));
    assert!(err("struct A").contains("expected 'handle'"));
    assert!(parse_vapi("module tindr").is_err());
    assert!(parse_vapi("contract x").is_err());
    // Events are calls from the host and need no handle.
    let api = parse_vapi(&format!(
        "{head}event start()\nevent alloc(len: i32) -> i32"
    ))
    .unwrap();
    assert_eq!(api.events.len(), 2);
}
