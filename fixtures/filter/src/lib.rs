//! A streaming filter: upper-cases stdin into stdout, one chunk at a time.
//!
//! Nothing here holds the whole input. The point of taking the streams as handles rather than a
//! `list<u8>` is that this runs on more data than the guest could ever allocate.
//!
//! It is also the proof that the guest SDK works the way an outside author would use it: there
//! is no `wit/` directory beside this file and no `wit-bindgen` dependency, only the one
//! annotation every microbe carries.

use microbe::guest::{InputStream, OutputStream, StreamError};

/// Chunk size to ask for. The host may hand back less; that is not an error.
const CHUNK: u64 = 64 * 1024;

#[microbe::main]
fn shout(stdin: InputStream, stdout: OutputStream, stderr: OutputStream) -> Result<(), u8> {
    let mut total: u64 = 0;
    loop {
        match stdin.blocking_read(CHUNK) {
            Ok(chunk) if chunk.is_empty() => continue,
            Ok(chunk) => {
                total += chunk.len() as u64;
                let shouted: Vec<u8> = chunk.iter().map(u8::to_ascii_uppercase).collect();
                if write_all(&stdout, &shouted).is_err() {
                    return Err(3);
                }
            }
            Err(StreamError::Closed) => break,
            Err(StreamError::LastOperationFailed(_)) => return Err(4),
        }
    }
    let _ = write_all(&stderr, format!("shouted {total} bytes\n").as_bytes());
    Ok(())
}

/// Write every byte, honouring the permit the stream grants.
///
/// **A WASI output stream says how much it will take**, and writing past that is a trap rather
/// than a short write: `blocking-write-and-flush` is documented to accept at most 4096 bytes and
/// `check-write` is the real answer. A filter reads in whatever chunk suits it and writes in
/// whatever chunk the stream allows, and the two sizes have nothing to do with each other.
fn write_all(out: &OutputStream, mut bytes: &[u8]) -> Result<(), StreamError> {
    while !bytes.is_empty() {
        let permit = out.check_write()? as usize;
        if permit == 0 {
            out.subscribe().block();
            continue;
        }
        let take = permit.min(bytes.len());
        out.write(&bytes[..take])?;
        bytes = &bytes[take..];
    }
    out.blocking_flush()
}
