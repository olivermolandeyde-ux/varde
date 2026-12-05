// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

// Ui: the right to show one window. The app describes its views as a tree
// of nodes; the host owns layout, drawing and input.
handle Ui

// Starts a new description of the tree. Nodes not mentioned before
// `ui_commit` are removed. `generation` is the app's picture counter; the
// host passes the same number back in `ui_event` (0.8).
fn ui_begin(ui: Ui, generation: i32)

// Declares node `id` (chosen by the app, stable between updates) of the
// given kind under `parent` (0 = root). Children appear in call order.
fn ui_node(ui: Ui, id: i32, parent: i32, kind: i32)
fn ui_text(ui: Ui, id: i32, ptr: i32, len: i32)
fn ui_prop(ui: Ui, id: i32, prop: i32, value: i32)
// Placeholder text of a text field (shown while it is empty).
fn ui_hint(ui: Ui, id: i32, ptr: i32, len: i32)

// Asks for `ui_event` calls with this `callback` number when `event`
// happens on node `id`.
fn ui_on(ui: Ui, id: i32, event: i32, callback: i32)
fn ui_commit(ui: Ui)

// The user did something. `ptr`/`len` is event data (for example the new
// text of a text field) in a buffer the host got from `alloc`.
event ui_event(callback: i32, generation: i32, ptr: i32, len: i32)

// The host needs `len` bytes in the app's memory. Returns the address.
event alloc(len: i32) -> i32
