// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

// Files: the right to the app's own storage area.
// Dir: the right to one folder and everything below it, nothing above.
// File: one open file.
handle Files
handle Dir
handle File

// Names are UTF-8, relative, and may not contain "..", a leading "/" or NUL.
fn files_dir(files: Files, name_ptr: i32, name_len: i32) -> Dir
fn dir_subdir(dir: Dir, name_ptr: i32, name_len: i32) -> Dir
fn dir_close(dir: Dir)

// Result value: a File handle.
async fn dir_open(dir: Dir, name_ptr: i32, name_len: i32) -> File
async fn dir_create(dir: Dir, name_ptr: i32, name_len: i32) -> File
async fn dir_remove(dir: Dir, name_ptr: i32, name_len: i32) -> i32

// Result value: bytes read or written (0 at end of file).
async fn file_read(file: File, buf_ptr: i32, buf_len: i32, offset: i64) -> i32
async fn file_write(file: File, ptr: i32, len: i32, offset: i64) -> i32
async fn file_size(file: File) -> i64
fn file_close(file: File)

// Services only: the blocking forms. A negative result is -(status code),
// the same codes an async operation gives through `resume`.
blocking fn file_size_now(file: File) -> i64
blocking fn file_read_now(file: File, buf_ptr: i32, buf_len: i32, offset: i64) -> i32
