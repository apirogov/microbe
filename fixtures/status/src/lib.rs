//! A filter that exists to return a status: it reads a decimal number and ends with it.
//!
//! The streaming shape's status is a **return value**, not a `wasi:cli/exit` call, which is the
//! half of the signature the `filter` fixture never exercises -- it always succeeds. The
//! interesting case is `err(0)`, a declared failure that named no code: the way to say zero is
//! `ok`, so the host must not read that back as success.
//!
//! Empty input is `ok`. Anything that is not a number in `0..=255` is `err(255)`.

use microbe::guest::{InputStream, OutputStream, StreamError};

const CHUNK: u64 = 4096;

#[microbe::main]
fn status(stdin: InputStream, _stdout: OutputStream, _stderr: OutputStream) -> Result<(), u8> {
    let mut text = Vec::new();
    loop {
        match stdin.blocking_read(CHUNK) {
            Ok(chunk) => text.extend_from_slice(&chunk),
            Err(StreamError::Closed) => break,
            Err(StreamError::LastOperationFailed(_)) => return Err(254),
        }
    }
    let text = String::from_utf8_lossy(&text);
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    match text.parse::<u8>() {
        Ok(code) => Err(code),
        Err(_) => Err(255),
    }
}
