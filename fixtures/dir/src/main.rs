//! Does something in a directory, and reports exactly what it could and could not reach.
//!
//! Driven by its arguments so one image covers every case a grant can produce:
//!
//!   list <dir>            print the entries of <dir>, sorted
//!   read <file>           print the contents of <file>
//!   write <file> <text>   write <text> to <file>
//!
//! Every failure is printed rather than panicked, because what a *refused* microbe does is as
//! much the subject of a test as what a granted one does -- and a panic would collapse the
//! interesting cases into one trap.

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout();

    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["list", dir] => std::fs::read_dir(dir)
            .map(|entries| {
                let mut names: Vec<String> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                names.join("\n")
            })
            .map_err(|e| e.to_string()),
        ["read", file] => std::fs::read_to_string(file).map_err(|e| e.to_string()),
        ["write", file, text] => {
            std::fs::write(file, text).map(|()| "written".to_string()).map_err(|e| e.to_string())
        }
        // Everything below exists to be REFUSED, which is the half of a sandbox worth testing.
        // A read-only mount that only refuses `write` has been tested against one verb out of
        // five, and an escape is not a write at all.
        ["remove", file] => {
            std::fs::remove_file(file).map(|()| "removed".into()).map_err(|e| e.to_string())
        }
        ["create-dir", dir] => {
            std::fs::create_dir(dir).map(|()| "created".into()).map_err(|e| e.to_string())
        }
        ["rename", from, to] => {
            std::fs::rename(from, to).map(|()| "renamed".into()).map_err(|e| e.to_string())
        }
        // No `symlink` verb: creating one needs `std::os::wasi::fs::symlink_path`, which is
        // nightly-only, so whether a guest can *make* an escaping link is untested here. What is
        // tested is whether it can *follow* one, which is the case that matters -- a link planted
        // in a directory someone granted.
        other => Err(format!(
            "usage: list|read|write|remove|create-dir|rename ...; got {other:?}"
        )),
    };

    match result {
        Ok(text) => writeln!(out, "ok: {text}").expect("write stdout"),
        // The kind, not the message: an operating system's wording is not a contract, and a test
        // that pinned it would be pinning the libc rather than the sandbox.
        Err(e) => writeln!(out, "denied: {}", classify(&e)).expect("write stdout"),
    }
    out.flush().expect("flush stdout");
}

/// Collapse an error to the fact a test cares about: was it refused, or was it absent?
fn classify(message: &str) -> &'static str {
    let m = message.to_ascii_lowercase();
    if m.contains("permission") || m.contains("denied") || m.contains("not permitted") {
        "access"
    } else if m.contains("no such") || m.contains("not found") {
        "absent"
    } else {
        "other"
    }
}
