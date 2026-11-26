//! Starts a child and never joins it, then waits to see whether it ran.
//!
//! **This is the one case that tells a started child from a deferred one.** Everywhere else a
//! parent joins what it starts, and a host that did all the work inside `join` would be
//! indistinguishable from one that did it at `start`. Here nothing is joined: the parent starts
//! its child, then watches a directory both of them hold for the file the child writes.
//!
//! The waiting is what makes it decidable rather than a race. A parent that gave up after one
//! look would be reporting its own scheduling luck; this one looks until the file appears or
//! until it has looked often enough that a running child would have finished many times over,
//! and says which happened.
//!
//! `orphan SPORE PATH [GRANT...]` -- the child is started with `write PATH ran`, which is the
//! `dir` fixture's own argument vector.

/// Enough looks that a child which is running will have finished, and few enough that a child
/// which is not leaves the test in seconds rather than at the wall-clock ceiling.
const LOOKS: usize = 10_000;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [spore, path, hand_on @ ..] = args.as_slice() else {
        println!("orphan: say SPORE PATH [GRANT...]");
        return;
    };
    let hand_on: Vec<&str> = hand_on.iter().map(String::as_str).collect();

    let child = match microbe::guest::spawn(spore, &hand_on) {
        Ok(child) => child,
        Err(r) => {
            println!("open {}", microbe::guest::refusal_text(&r));
            return;
        }
    };

    let arguments = ["write".to_string(), path.clone(), "ran".to_string()];
    if let Err(r) = child.start(&arguments) {
        println!("start {}", microbe::guest::refusal_text(&r));
        return;
    }

    // Deliberately no `join`. The child is held open -- dropping it here would close the child
    // before it could finish, which is `close` doing its job and not evidence about `start`.
    for _ in 0..LOOKS {
        if std::fs::metadata(path).is_ok() {
            println!("it ran without being joined");
            return;
        }
    }
    println!("it never ran");
}
