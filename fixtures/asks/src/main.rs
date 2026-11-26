//! Asks what it holds before reaching for anything, and degrades on purpose.
//!
//! This is the point of `introspect`: without it a microbe discovers its authority only by trying
//! and reading the failure, so a well-written one has no way to behave differently on purpose.
//! Here the clock is a worked example -- it reports a timestamp where it was granted a clock and
//! says so where it was not, instead of printing the epoch as though that were the time.
//!
//! An ordinary Rust program otherwise: `println!` is the granted stdout. The SDK is here for the
//! one thing plain Rust cannot reach.

fn main() {
    let held = microbe::guest::granted();
    println!("granted: {}", held.join(","));
    println!("digest: {}", &microbe::guest::image_digest()[..16]);

    // What it is held to, which is how a microbe that knows its own floor stops on its first
    // instruction instead of dying halfway through.
    for a in microbe::guest::allowances() {
        match a.bound {
            Some(b) => println!("allows {}: {b}", a.quantity),
            None => println!("allows {}: unbounded", a.quantity),
        }
    }

    // The branch the capability exists for. Reaching for a withheld clock would succeed and
    // return a constant, which is exactly the thing a report should not print as a time.
    if microbe::guest::holds("wall-clock") {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        println!("at: {now}");
    } else {
        println!("at: unknown -- no wall-clock, so this report is not timestamped");
    }
}
