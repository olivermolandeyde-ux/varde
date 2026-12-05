// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

// Every app and service gets one Log handle (number 1) at start.
handle Log

// Writes one line of UTF-8 text. The host appends the line break.
fn log_write(log: Log, ptr: i32, len: i32)
