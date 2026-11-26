//! A live pipe between two runs.
//!
//! Composing microbes used to mean capturing one's output into a [`CappedPipe`] and handing the
//! bytes to the next as `Stdin::Bytes`. That works and it is the wrong shape twice over: the
//! whole of the intermediate result sits in host memory, and it sits there behind a *ceiling*,
//! so a pipeline silently truncates at whatever `--output` allows. A microbe built to stream
//! more than it can allocate could not be composed with another one.
//!
//! What a pipe needs is an end that is live: bytes leave the producer and arrive at the
//! consumer while both are running, with a bounded buffer between them providing backpressure.
//! That is `tokio::io::simplex`, wrapped at each end in the stream types wasmtime-wasi already
//! has -- [`AsyncReadStream`] and [`AsyncWriteStream`], which run the transfer on its own
//! worker so a blocked guest does not block the reactor.
//!
//! **An end can be taken once.** Every other [`Source`](crate::process::Source) can be viewed
//! again -- bytes in memory have a cursor, the host's stdin has a descriptor -- but a pipe has
//! one reader and one writer, and handing out a second view would mean two consumers splitting
//! a stream between them. So these hold the half in an `Option` and take it; a second take
//! finds the end already gone, which is the honest answer and not a panic.
//!
//! **Nothing here is an authority.** A pipe end is built by whoever arranges the pipeline and
//! arrives as the run's `stdin` or `stdout` setting, exactly as `Inherit` and `Capture` do --
//! and the `stdio` capability still decides whether the run reaches it at all.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncRead, AsyncWrite};

/// How much a pipe holds before the producer has to wait for the consumer.
///
/// Backpressure is the point, so this is small enough that a runaway producer cannot grow the
/// host's memory and large enough that the two are not trading single reads.
pub const BUFFER: usize = 64 * 1024;

type Reader = Box<dyn AsyncRead + Send + Sync + Unpin>;
type Writer = Box<dyn AsyncWrite + Send + Sync + Unpin>;

/// The read end of a live pipe, for the run that consumes it.
#[derive(Clone)]
pub struct LiveIn(Arc<Mutex<Option<Reader>>>);

/// The write end of a live pipe, for the run that produces it.
#[derive(Clone)]
pub struct LiveOut(Arc<Mutex<Option<Writer>>>);

/// A pipe from one run to the next: nothing in between, and a bounded buffer for backpressure.
pub fn pipe() -> (LiveOut, LiveIn) {
    let (reader, writer) = tokio::io::simplex(BUFFER);
    (LiveOut(held(Box::new(Closing(Some(writer))))), LiveIn(held(Box::new(reader))))
}

/// A write end that **shuts down when it is dropped**, rather than merely ceasing to exist.
///
/// Measured, because the opposite is the obvious assumption: `tokio::io::simplex` gives its
/// reader no end-of-input when the write half is dropped. The halves share the stream behind
/// the reader's own handle, so the stream outlives the writer and a consumer blocks on a
/// producer that finished. Only `shutdown` sets the flag that ends the read.
///
/// Nothing above this knows when a producer is done -- a guest writing through
/// `wasi:io/streams` has no "and that is all" to express, and the host learns it by the stream
/// resource being dropped. So the close belongs here, where the drop lands. `shutdown` is
/// async and `Drop` is not, so it goes to the reactor the pipeline is already running on;
/// without one there is nothing waiting on the other end either.
struct Closing(Option<tokio::io::WriteHalf<tokio::io::SimplexStream>>);

impl Drop for Closing {
    fn drop(&mut self) {
        use tokio::io::AsyncWriteExt as _;
        if let (Some(mut writer), Ok(handle)) =
            (self.0.take(), tokio::runtime::Handle::try_current())
        {
            handle.spawn(async move {
                let _ = writer.shutdown().await;
            });
        }
    }
}

impl AsyncWrite for Closing {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.0.as_mut() {
            Some(writer) => std::pin::Pin::new(writer).poll_write(cx, buf),
            None => std::task::Poll::Ready(Ok(buf.len())),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.0.as_mut() {
            Some(writer) => std::pin::Pin::new(writer).poll_flush(cx),
            None => std::task::Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.0.as_mut() {
            Some(writer) => std::pin::Pin::new(writer).poll_shutdown(cx),
            None => std::task::Poll::Ready(Ok(())),
        }
    }
}

fn held<T>(value: T) -> Arc<Mutex<Option<T>>> {
    Arc::new(Mutex::new(Some(value)))
}

impl LiveIn {
    /// The end itself, taken. A second call finds it gone.
    pub fn take(&self) -> Option<Reader> {
        self.0.lock().unwrap().take()
    }
}

impl LiveOut {
    pub fn take(&self) -> Option<Writer> {
        self.0.lock().unwrap().take()
    }
}

// Implementing WASI's own stdio traits rather than building streams by hand: a pipe end then
// goes wherever the host's own stdin and stdout go -- bound to an instance by the builder, or
// turned into a handle with the `p2_stream` these traits already provide -- and there is one
// definition of what this end is rather than one per place it is used.
impl wasmtime_wasi::cli::IsTerminal for LiveIn {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl wasmtime_wasi::cli::StdinStream for LiveIn {
    fn async_stream(&self) -> Box<dyn AsyncRead + Send + Sync> {
        // Taken: the end is gone and what is left is end-of-input, which is what a consumer
        // whose producer has finished should see anyway.
        match self.take() {
            Some(reader) => reader,
            None => Box::new(tokio::io::empty()),
        }
    }
}

impl wasmtime_wasi::cli::IsTerminal for LiveOut {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl wasmtime_wasi::cli::StdoutStream for LiveOut {
    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        match self.take() {
            Some(writer) => writer,
            None => Box::new(tokio::io::sink()),
        }
    }
}

// A pipe end has no contents to show and printing its address would say nothing, so both say
// only whether they are still there -- which is the one fact about them worth reading back.
impl std::fmt::Debug for LiveIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.lock().unwrap().is_some() { "LiveIn(open)" } else { "LiveIn(taken)" })
    }
}

impl std::fmt::Debug for LiveOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.lock().unwrap().is_some() {
            "LiveOut(open)"
        } else {
            "LiveOut(taken)"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use wasmtime_wasi::cli::{StdinStream as _, StdoutStream as _};

    #[tokio::test]
    async fn an_end_can_be_taken_once() {
        // Not a detail: a second view would be two consumers splitting one stream between
        // them, each seeing whichever bytes it happened to win. The second taker gets the
        // empty state instead, which is what a consumer whose producer finished would see.
        let (out, input) = pipe();
        assert!(input.take().is_some(), "the first taker gets the end");
        assert!(input.take().is_none(), "and the second does not");
        assert!(out.take().is_some());
        assert!(out.take().is_none());
    }

    #[tokio::test]
    async fn a_taken_end_still_answers_as_a_stream() {
        // The second asker must get a well-formed empty stream rather than a panic: a pipeline
        // arranges these, and a stage finding its end already gone is a race to survive, not
        // an invariant to assert.
        let (out, input) = pipe();
        drop(input.take());
        drop(out.take());
        let _ = input.async_stream();
        let _ = out.async_stream();
    }

    #[tokio::test]
    async fn the_write_end_closes_when_it_is_dropped() {
        // **The measured one.** `tokio::io::simplex` gives its reader no end-of-input when the
        // write half is dropped -- the halves share the stream behind the reader's handle, so
        // it outlives the writer. Only `shutdown` ends the read, which is why `Closing` exists
        // and why this test does: without it, a consumer waits forever on a producer that
        // finished, and the deadlock shows up three layers up in a pipeline.
        let (out, input) = pipe();
        let mut writer = out.take().expect("the write end");
        writer.write_all(b"done").await.unwrap();
        drop(writer);

        let mut reader = input.take().expect("the read end");
        let mut buf = Vec::new();
        let read =
            tokio::time::timeout(std::time::Duration::from_secs(5), reader.read_to_end(&mut buf))
                .await
                .expect("the reader never saw the end of the pipe");
        assert_eq!(read.unwrap(), 4);
        assert_eq!(buf, b"done");
    }
}
