//! Reports exactly what it can see of its environment, and nothing else.
//!
//! The point is to make a grant *observable from inside*. An audit saying a variable was allowed
//! proves the host decided to allow it; only the guest printing the value proves the value
//! actually arrived. A microbe that is granted nothing prints nothing, which is the same code
//! path and the same evidence.

use std::io::Write;

fn main() {
    // Sorted, so a test can compare the whole listing rather than hunt for a line in it.
    let mut seen: Vec<(String, String)> = std::env::vars().collect();
    seen.sort();

    let mut out = std::io::stdout();
    for (name, value) in &seen {
        writeln!(out, "{name}={value}").expect("write stdout");
    }
    writeln!(out, "total: {}", seen.len()).expect("write stdout");
    out.flush().expect("flush stdout");
}
