// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `varde profile`: runs a program on Varde's own engine and counts calls
//! and instructions per function (V12.7).
//!
//! The program is built the way `varde build --debug` builds it (without the
//! optimiser), so every Varde function has a frame of its own. One
//! instruction is one interpreter step, the unit of fuel; the counts are the
//! same on every run and every machine.

use varde_syntax::Lang;

use crate::debuginfo;

/// One row of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub calls: u64,
    pub self_instr: u64,
    /// `None` for the runtime row: its functions call each other and the
    /// program, so no single total makes sense.
    pub total_instr: Option<u64>,
}

/// What a run counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Varde functions by name, most expensive (total) first, then by name;
    /// the runtime row last.
    pub rows: Vec<Row>,
    pub instructions: u64,
    /// What the program printed, and the trap if it ended in one.
    pub log: String,
    pub trap: Option<String>,
}

/// Runs `src` and counts. Compile errors are returned as they are.
pub fn run(src: &str) -> Result<Report, Vec<varde_syntax::Diagnostic>> {
    let wasm = crate::compile_debug(src, None)?;
    let entries = debuginfo::read(&wasm).unwrap_or_default();
    let (log, result, profile) = varde_host_mock::run_profiled(&wasm, varde_host_mock::FUEL);
    let profile = profile.unwrap_or_default();
    let mut rows: Vec<Row> = Vec::new();
    let mut user = vec![false; profile.calls.len()];
    for entry in &entries {
        let i = entry.index as usize;
        if i >= profile.calls.len() {
            continue;
        }
        user[i] = true;
        // A name can belong to several functions (generic instances, the
        // methods of different types): one row per name.
        match rows.iter_mut().find(|r| r.name == entry.name) {
            Some(row) => {
                row.calls += profile.calls[i];
                row.self_instr += profile.self_instr[i];
                row.total_instr = row.total_instr.map(|t| t + profile.total_instr[i]);
            }
            None => rows.push(Row {
                name: entry.name.clone(),
                calls: profile.calls[i],
                self_instr: profile.self_instr[i],
                total_instr: Some(profile.total_instr[i]),
            }),
        }
    }
    rows.retain(|r| r.calls > 0);
    rows.sort_by(|a, b| {
        b.total_instr
            .cmp(&a.total_instr)
            .then_with(|| a.name.cmp(&b.name))
    });
    let (mut calls, mut self_instr) = (0, 0);
    for (i, is_user) in user.iter().enumerate() {
        if !is_user {
            calls += profile.calls[i];
            self_instr += profile.self_instr[i];
        }
    }
    if calls > 0 {
        rows.push(Row {
            name: String::new(),
            calls,
            self_instr,
            total_instr: None,
        });
    }
    let (log, trap) = match result {
        Ok(output) => (output.log, None),
        Err(message) => (log, Some(message)),
    };
    Ok(Report {
        rows,
        instructions: profile.instructions,
        log,
        trap,
    })
}

/// The table as text. `top` limits the number of Varde functions shown.
pub fn render(report: &Report, lang: Lang, top: Option<usize>) -> String {
    let (h_fn, h_calls, h_self, h_total, h_pct, runtime, sum, trap) = match lang {
        Lang::English => (
            "function",
            "calls",
            "self",
            "total",
            "self %",
            "(runtime)",
            "instructions in all",
            "the program stopped with",
        ),
        Lang::Norwegian => (
            "funksjon",
            "kall",
            "egne",
            "totalt",
            "egne %",
            "(kjøretid)",
            "instruksjoner i alt",
            "programmet stoppet med",
        ),
    };
    let shown: Vec<&Row> = report
        .rows
        .iter()
        .filter(|r| r.total_instr.is_some())
        .take(top.unwrap_or(usize::MAX))
        .chain(report.rows.iter().filter(|r| r.total_instr.is_none()))
        .collect();
    let width = shown
        .iter()
        .map(|r| {
            if r.total_instr.is_none() {
                runtime.chars().count()
            } else {
                r.name.chars().count()
            }
        })
        .chain([h_fn.chars().count()])
        .max()
        .unwrap_or(0);
    let mut out =
        format!("{h_fn:<width$}  {h_calls:>10}  {h_self:>12}  {h_total:>12}  {h_pct:>7}\n");
    for row in shown {
        let name = if row.total_instr.is_none() {
            runtime
        } else {
            row.name.as_str()
        };
        let total = row
            .total_instr
            .map_or_else(|| "-".to_string(), |t| t.to_string());
        let pct = if report.instructions == 0 {
            0.0
        } else {
            row.self_instr as f64 * 100.0 / report.instructions as f64
        };
        out.push_str(&format!(
            "{name:<width$}  {:>10}  {:>12}  {total:>12}  {pct:>6.1}%\n",
            row.calls, row.self_instr
        ));
    }
    out.push_str(&format!("{sum}: {}\n", report.instructions));
    if let Some(t) = &report.trap {
        out.push_str(&format!("{trap}: {t}\n"));
    }
    out
}
