//! Reaches for everything a grant might withhold, and reports what answered.
//!
//! Each line prints a **value**, not a verdict, so the test decides what it means and two runs can
//! be compared. A probe that printed "reachable" would be asserting its own conclusion -- and did:
//! the first version of this file tested randomness with `DefaultHasher`, which is seeded with
//! fixed keys and never touches the system generator, so it printed the same number whether the
//! capability was granted or not.

use std::io::Write;

fn main() {
    let mut out = std::io::stdout();

    // `wasi:clocks/wall-clock`. Seconds since the epoch: 0 is a clock that was withheld.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    writeln!(out, "wall: {secs}").unwrap();

    // `wasi:clocks/monotonic-clock`. Elapsed nanoseconds across real work: 0 is a clock that
    // never advances, which is what a withheld one does.
    let start = std::time::Instant::now();
    let mut spin = 0u64;
    for i in 0..2_000_000u64 {
        spin = spin.wrapping_add(i);
    }
    std::hint::black_box(spin);
    writeln!(out, "monotonic: {}", start.elapsed().as_nanos()).unwrap();

    // `wasi:random/random`, through the one std API that actually draws from it. A withheld
    // generator is a fixed stream, so this is equal across runs.
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write(b"microbe");
    writeln!(out, "random: {}", h.finish()).unwrap();

    // `wasi:sockets` -- loopback, so no name lookup and no route is needed.
    match std::net::TcpStream::connect("127.0.0.1:9") {
        Ok(_) => writeln!(out, "socket: connected").unwrap(),
        Err(e) => writeln!(out, "socket: {:?}", e.kind()).unwrap(),
    }

    // `wasi:filesystem/preopens`.
    match std::fs::read_dir(".") {
        Ok(_) => writeln!(out, "cwd: readable").unwrap(),
        Err(e) => writeln!(out, "cwd: {:?}", e.kind()).unwrap(),
    }

    // `wasi:cli/environment.initial-cwd`, which is wired with the rest of that interface and
    // returns a PATH. A host path here would say where on the host the run was started from --
    // not authority, but a fact about the host that nothing granted.
    match std::env::current_dir() {
        Ok(p) => writeln!(out, "cwd-name: {}", p.display()).unwrap(),
        Err(e) => writeln!(out, "cwd-name: {:?}", e.kind()).unwrap(),
    }

    out.flush().unwrap();
}
