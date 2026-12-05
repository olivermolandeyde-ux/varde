// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

handle Net
handle Response

// HTTP GET. Result value: a Response handle.
async fn net_get(net: Net, url_ptr: i32, url_len: i32) -> Response
fn response_status(response: Response) -> i32

// Result value: bytes read into the buffer (0 when the body is done).
async fn response_read(response: Response, buf_ptr: i32, buf_len: i32) -> i32
fn response_close(response: Response)
