//! A filter that reaches its streams by both routes, so the host can be held to joining them.
//!
//! A filter is handed three stream handles, and it is also a std Rust program with `println!`,
//! `std::io::stdin` and a panic handler, all of which go through `wasi:cli` instead. Those are
//! two routes to the same three streams, and a guest should not have to know which one the host
//! wired -- least of all for a panic message, whose route the author never chose at all.
//!
//! So this reads five bytes through the handle and then tries `std::io::stdin` for the rest, and
//! says what each gave it. The signature owns the input (`docs/spec.md`, "The signature owns its
//! streams"), so `std::io::stdin` must find nothing; an earlier `dup(2)` arrangement, where both
//! were views of one shared cursor, is superseded.
//!
//! It ends with 251 if `std::io::stdin` finds anything at all, which is how a host that bound the
//! instance's stdin to the handle's source gets reported: under a withheld grant no output stream
//! is read back, so the exit value is the only thing that carries.

use microbe::guest::{InputStream, OutputStream, StreamError};

#[microbe::main]
fn chatter(stdin: InputStream, stdout: OutputStream, stderr: OutputStream) -> Result<(), u8> {
    let head = match stdin.blocking_read(5) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(StreamError::Closed) => String::new(),
        Err(StreamError::LastOperationFailed(_)) => return Err(254),
    };

    if head == "panic" {
        // The case the author picked no route for. It leaves through `wasi:cli/stderr`.
        panic!("chatter panicked as instructed");
    }

    // The rest of the very same input, through the other route.
    let mut tail = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut tail).map_err(|_| 252u8)?;

    // **The signature took stdin, so this route must find nothing -- ever.** Not "nothing
    // when the handle also found nothing": a three-handle signature owns the input whatever
    // the grant says, and a byte reaching `std::io::stdin` means the instance's own stdin
    // was bound to the same source the handle reads. That is the cursor race the ownership
    // rule exists to remove, and the earlier form of this check could not see it -- it
    // asked whether the two routes *disagreed*, which they no longer can.
    //
    // Said through the EXIT VALUE, because under a withheld grant no output stream is read.
    if !tail.is_empty() {
        return Err(251);
    }

    say(&stdout, format!("handle read: {head:?}\n"))?;
    println!("std::io::stdin read: {tail:?}");
    say(&stderr, "handle-stderr\n".to_string())?;
    eprintln!("eprintln");
    Ok(())
}

/// Writes through a handle, honouring the permit the stream grants.
fn say(out: &OutputStream, text: String) -> Result<(), u8> {
    let mut bytes = text.as_bytes();
    while !bytes.is_empty() {
        let permit = out.check_write().map_err(|_| 253u8)? as usize;
        if permit == 0 {
            out.subscribe().block();
            continue;
        }
        let take = permit.min(bytes.len());
        out.write(&bytes[..take]).map_err(|_| 253u8)?;
        bytes = &bytes[take..];
    }
    out.blocking_flush().map_err(|_| 253u8)
}
