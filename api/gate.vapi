// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

// Gate: one end of a message channel to a service.
handle Gate

// Sends a request and waits for the reply. The reply is copied to
// `reply_ptr`; result value: its length, or the needed length if it is
// larger than `reply_cap` (then nothing was copied; call `gate_reply_read`).
async fn gate_call(gate: Gate, ptr: i32, len: i32, reply_ptr: i32, reply_cap: i32) -> i32
fn gate_reply_read(gate: Gate, reply_ptr: i32, reply_cap: i32) -> i32

// Sends a handle along with the next `gate_call`, giving the right away.
// `handle` may be of any handle type, so it is an i32 here; the host checks
// that it is a live handle of this module and traps otherwise.
fn gate_attach(gate: Gate, handle: i32)
fn gate_close(gate: Gate)

// Service side: a request arrived on `gate`. `request` identifies it.
event gate_message(gate: i32, request: i32, ptr: i32, len: i32)

// Service side: answers `request`. status 0 = ok, otherwise an error code.
fn gate_reply(gate: Gate, request: i32, status: i32, ptr: i32, len: i32)
