// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

handle Clock

// Milliseconds since 1970-01-01T00:00:00Z.
fn clock_now(clock: Clock) -> i64

// Nanoseconds from a clock that never goes backwards.
fn clock_monotonic(clock: Clock) -> i64

// Resumes after at least `ms` milliseconds. Result value is 0.
async fn clock_sleep(clock: Clock, ms: i64) -> i32

// Returns after at least `ms` milliseconds. Services only.
blocking fn clock_sleep_blocking(clock: Clock, ms: i64)
