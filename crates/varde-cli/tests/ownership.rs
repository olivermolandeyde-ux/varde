// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V8 hardening: the mock host owns its module bytes, and reloading does
//! not leave the old copy behind. The allocator counter sees the whole
//! test process, so this file holds exactly one test.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use varde_host_mock::host::App;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every allocation and deallocation goes to `System` unchanged;
// the counter only observes the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

fn teller(prefix: &str) -> String {
    format!(
        "app Teller {{
    @tilstand var antall = 0
    vis {{
        Kolonne(avstand: .m) {{
            Tekst(\"{prefix}\\(antall)\")
            Knapp(\"Øk\") {{ antall += 1 }}
        }}
    }}
}}
"
    )
}

#[test]
fn repeated_reloads_do_not_grow_the_heap() {
    let wasm = varde_cli::compile(&teller("Trykk: ")).expect("compiles");
    let module = wasm.len();
    let mut app = App::load(&wasm, true, &[]).expect("loads");
    app.start().expect("starts");
    app.press("Øk").expect("press");
    // The first reload grows the instance's own buffers once; measure after.
    app.reload(&wasm).expect("reloads");
    let before = live();
    for _ in 0..50 {
        app.reload(&wasm).expect("reloads");
    }
    let after = live();
    assert!(app.tree().contains("Trykk: 1"), "{}", app.tree());
    let growth = after.saturating_sub(before);
    assert!(
        growth < 32 * 1024,
        "50 reloads grew the heap by {growth} bytes (the module is {module} bytes)"
    );
    drop(app);
    assert!(
        live() < after,
        "dropping the app did not free its module bytes"
    );
}
