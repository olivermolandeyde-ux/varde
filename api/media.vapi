// SPDX-License-Identifier: LicenseRef-VTL-1.0
// Tindr host contract. Format: see crates/varde-syntax/src/vapi.rs.
contract 0.8
module tindr

// Camera and Microphone: the right to capture. Tindr shows the user that
// capture is on for as long as a stream is open.
handle Camera
handle Microphone
handle VideoStream
handle AudioStream

// Result value: a stream handle. Fails with status 2 if the user says no.
async fn camera_open(camera: Camera, width: i32, height: i32) -> VideoStream

// Copies the next frame (RGBA, width * height * 4 bytes) into the buffer.
// Result value: bytes written.
async fn video_read(stream: VideoStream, buf_ptr: i32, buf_len: i32) -> i32
fn video_close(stream: VideoStream)

async fn microphone_open(microphone: Microphone, sample_rate: i32) -> AudioStream

// Copies captured samples (16-bit signed, mono, little endian).
// Result value: bytes written.
async fn audio_read(stream: AudioStream, buf_ptr: i32, buf_len: i32) -> i32
fn audio_close(stream: AudioStream)
