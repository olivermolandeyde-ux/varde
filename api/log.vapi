// SPDX-License-Identifier: Apache-2.0
// Tindr host contract 0.1 (draft). The .vapi format is defined in V1.
contract 0.1
module tindr

handle Log

// Writes one line of UTF-8 text to a log. The host appends the line break.
// Traps if `log` is not a log handle or the text is outside memory.
fn log_write(log: Log, ptr: i32, len: i32)
