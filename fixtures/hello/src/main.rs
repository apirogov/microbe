//! Smallest possible process-flavor microbe: proves the toolchain end to end.
//! Echoes its stdin, reports its args on stderr, and exits with the code it is told.

use std::io::{Read, Write};

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("read stdin");

    let args: Vec<String> = std::env::args().skip(1).collect();
    eprintln!("args: {}", args.join(","));

    let mut out = std::io::stdout();
    write!(out, "hello: {input}").expect("write stdout");
    out.flush().expect("flush stdout");

    // `exit <n>` lets a test drive a non-zero exit through wasi:cli/exit.
    if let Some(code) = args.first().and_then(|a| a.strip_prefix("exit=")) {
        std::process::exit(code.parse().expect("exit code"));
    }
}
