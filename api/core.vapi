// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

// Completion of async host functions. An `async fn` returns an operation id
// at once. Later the host calls `resume` exactly once for that id.
// status 0 = ok and `value` is the result; any other status is an error code
// (see docs/tindr-api.md) and `value` is 0.
event resume(op: i32, status: i32, value: i64)

// Called once after instantiation, before any other event (from V5).
event start()

// Entry point of programs with `fn main()`. Used until `start` takes over.
event main()
