//! A process microbe that uses its granted streams explicitly, instead of through `std`.
//!
//! `std` is perfectly good for this -- see the `hello` fixture, which is plain `println!` -- but
//! going through the interface directly shows what a stream actually is: a handle the host gave
//! us, with an end-of-stream we can observe and errors we can react to. It also gets a real exit
//! status, which the `wasi:cli/exit` interface `std` imports cannot carry.

use wasip2::cli::{environment, exit, stderr, stdin, stdout};
use wasip2::io::streams::StreamError;

/// How much to ask for per read. The host may hand back less; that is not an error.
const CHUNK: u64 = 4096;

fn main() {
    // Every one of these is an imported function. If the host did not wire it, there is nothing
    // behind it -- so this is the whole of our access to the outside world.
    let input = stdin::get_stdin();
    let output = stdout::get_stdout();
    let log = stderr::get_stderr();

    let mut total = 0usize;
    loop {
        match input.blocking_read(CHUNK) {
            Ok(bytes) if bytes.is_empty() => continue,
            Ok(bytes) => {
                total += bytes.len();
                let shouted: Vec<u8> = bytes.iter().map(u8::to_ascii_uppercase).collect();
                if output.blocking_write_and_flush(&shouted).is_err() {
                    // The stream we were handed is gone. Nothing to fall back on.
                    exit::exit_with_code(3);
                }
            }
            // End of input. Indistinguishable from "never granted any", which is the honest
            // shape of a WASI capability: it is absent, it does not announce a refusal.
            Err(StreamError::Closed) => break,
            Err(StreamError::LastOperationFailed(_)) => exit::exit_with_code(4),
        }
    }

    let _ = log.blocking_write_and_flush(format!("shouted {total} bytes\n").as_bytes());

    // `code=N` proves a numeric exit status survives, which needs this interface rather than
    // std's `process::exit`.
    if let Some(code) = environment::get_arguments()
        .iter()
        .find_map(|a| a.strip_prefix("code=").and_then(|n| n.parse::<u8>().ok()))
    {
        exit::exit_with_code(code);
    }
}
