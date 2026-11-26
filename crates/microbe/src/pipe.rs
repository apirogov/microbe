//! Capped output capture.
//!
//! Capturing a guest's output must not let the guest decide how much host memory to consume, so
//! a captured stream has a byte ceiling. Past that ceiling writes are accepted and discarded and
//! the stream remembers that it truncated -- the guest is not killed for being verbose, and the
//! caller can still tell that it did not see everything.
//!
//! Wasmtime's own `MemoryOutputPipe` traps the guest on overflow, which conflates "wrote too
//! much" with "misbehaved", so this is deliberately a separate implementation rather than a
//! wrapper around it.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::io::AsyncWrite;
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};

#[derive(Debug)]
struct Buf {
    bytes: Vec<u8>,
    cap: usize,
    truncated: bool,
}

impl Buf {
    /// Appends what fits and remembers whether anything did not. The one place the ceiling is
    /// applied, so a guest's write and a projected result are capped identically.
    fn put(&mut self, bytes: &[u8]) {
        let room = self.cap.saturating_sub(self.bytes.len());
        let take = room.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..take]);
        if take < bytes.len() {
            self.truncated = true;
        }
    }
}

/// A captured output stream with a byte ceiling. Cheap to clone; clones share one buffer.
#[derive(Debug, Clone)]
pub struct CappedPipe {
    inner: Arc<Mutex<Buf>>,
}

impl CappedPipe {
    pub fn new(cap: usize) -> Self {
        Self { inner: Arc::new(Mutex::new(Buf { bytes: Vec::new(), cap, truncated: false })) }
    }

    /// Bytes captured so far, up to the ceiling.
    pub fn contents(&self) -> Vec<u8> {
        self.inner.lock().unwrap().bytes.clone()
    }

    /// True if more was written than the ceiling allowed.
    pub fn truncated(&self) -> bool {
        self.inner.lock().unwrap().truncated
    }

    /// Writes bytes the *host* produced -- a projected result -- under the same ceiling.
    pub fn put(&self, bytes: &[u8]) {
        self.inner.lock().unwrap().put(bytes);
    }
}

impl IsTerminal for CappedPipe {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for CappedPipe {
    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(CappedWriter { inner: self.inner.clone() })
    }
}

struct CappedWriter {
    inner: Arc<Mutex<Buf>>,
}

impl AsyncWrite for CappedWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.inner.lock().unwrap().put(buf);
        // Report the whole write as accepted: the excess is dropped on purpose, and claiming a
        // short write would make the guest retry forever.
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
