// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V8.5: reload must compare the shape of globals and imports, not only
//! their counts. These modules are built with the compiler's own IR and
//! encoder, because Varde source cannot produce two apps with the same
//! global count and different types. `App::reload` is the real path.

use varde_host_mock::host::App;
use varde_ir::ir::{Func, Global, Import, Instr, Module, ValType};

type ImportSpec = (&'static str, &'static str, Vec<ValType>, Vec<ValType>);

fn module(imports: &[ImportSpec], globals: &[(ValType, bool)]) -> Vec<u8> {
    let mut m = Module {
        imports: imports
            .iter()
            .map(|(module, name, params, results)| Import {
                module: (*module).to_string(),
                name: (*name).to_string(),
                params: params.clone(),
                results: results.clone(),
            })
            .collect(),
        ..Module::default()
    };
    for (i, (ty, mutable)) in globals.iter().enumerate() {
        let init = match ty {
            ValType::I32 => Instr::I32Const(0),
            ValType::I64 => Instr::I64Const(0),
            ValType::F64 => Instr::F64Const(0.0),
        };
        m.add_global(Global {
            name: format!("g{i}"),
            ty: *ty,
            mutable: *mutable,
            init,
        });
    }
    m.memory_pages = 1;
    m.memory_export = Some("memory".into());
    m.add_func(Func {
        name: "render".into(),
        params: vec![],
        results: vec![],
        locals: vec![],
        body: vec![],
        export: Some("render".into()),
    });
    m.seal_table();
    varde_wasmgen::emit(&m)
}

fn ui_imports() -> Vec<ImportSpec> {
    vec![
        (
            "tindr",
            "ui_begin",
            vec![ValType::I32, ValType::I32],
            vec![],
        ),
        ("tindr", "ui_commit", vec![ValType::I32], vec![]),
    ]
}

fn globals() -> Vec<(ValType, bool)> {
    vec![(ValType::I32, true), (ValType::I64, true)]
}

fn app(wasm: &[u8]) -> App {
    App::load(wasm, true, &[]).expect("loads")
}

#[test]
fn identical_globals_and_imports_reload() {
    let mut a = app(&module(&ui_imports(), &globals()));
    a.reload(&module(&ui_imports(), &globals()))
        .expect("the same shape reloads");
}

#[test]
fn a_global_type_change_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &ui_imports(),
            &[(ValType::I32, true), (ValType::I32, true)],
        ))
        .expect_err("refuses");
    assert!(error.contains("globals"), "{error}");
    // The old instance is still the one that answers: the same code reloads.
    a.reload(&module(&ui_imports(), &globals()))
        .expect("the old shape still reloads");
}

#[test]
fn a_pointer_like_global_becoming_an_integer_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &ui_imports(),
            &[(ValType::I64, true), (ValType::I64, true)],
        ))
        .expect_err("refuses");
    assert!(error.contains("globals"), "{error}");
}

#[test]
fn a_global_reordering_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &ui_imports(),
            &[(ValType::I64, true), (ValType::I32, true)],
        ))
        .expect_err("refuses");
    assert!(error.contains("globals"), "{error}");
}

#[test]
fn a_global_mutability_change_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &ui_imports(),
            &[(ValType::I32, false), (ValType::I64, true)],
        ))
        .expect_err("refuses");
    assert!(error.contains("globals"), "{error}");
}

#[test]
fn another_imported_function_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &[
                (
                    "tindr",
                    "ui_begin",
                    vec![ValType::I32, ValType::I32],
                    vec![],
                ),
                ("tindr", "ui_node", vec![ValType::I32], vec![]),
            ],
            &globals(),
        ))
        .expect_err("refuses");
    assert!(error.contains("import"), "{error}");
}

#[test]
fn another_import_module_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &[
                (
                    "annet",
                    "ui_begin",
                    vec![ValType::I32, ValType::I32],
                    vec![],
                ),
                ("tindr", "ui_commit", vec![ValType::I32], vec![]),
            ],
            &globals(),
        ))
        .expect_err("refuses");
    assert!(error.contains("import"), "{error}");
}

#[test]
fn another_import_parameter_type_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &[
                ("tindr", "ui_begin", vec![ValType::I32], vec![]),
                ("tindr", "ui_commit", vec![ValType::I32], vec![]),
            ],
            &globals(),
        ))
        .expect_err("refuses");
    assert!(error.contains("import"), "{error}");
}

#[test]
fn another_import_result_type_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let error = a
        .reload(&module(
            &[
                (
                    "tindr",
                    "ui_begin",
                    vec![ValType::I32, ValType::I32],
                    vec![ValType::I32],
                ),
                ("tindr", "ui_commit", vec![ValType::I32], vec![]),
            ],
            &globals(),
        ))
        .expect_err("refuses");
    assert!(error.contains("import"), "{error}");
}

#[test]
fn an_import_reordering_is_refused() {
    let mut a = app(&module(&ui_imports(), &globals()));
    let mut swapped = ui_imports();
    swapped.swap(0, 1);
    let error = a
        .reload(&module(&swapped, &globals()))
        .expect_err("refuses");
    assert!(error.contains("import"), "{error}");
}
