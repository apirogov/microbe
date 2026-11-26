//! Spawns other microbes and reports what they produced, or why it could not.
//!
//! The argument vector is `COUNT SPORE [GRANT...] [-- CHILD ARGUMENT...]`, so one fixture drives
//! every case a test wants: a spawn that works, one refused for authority it was never given, one
//! naming a spore nobody offered, and a second spawn its parent has no budget left for.
//!
//! A grant is spelled the way an operator spells one -- `stdio`, or `fs=/data:ro` -- because the
//! parent-to-child edge and the operator-to-root edge are the same edge.
//!
//! Every child is **held open until the end**, rather than closed as soon as it is joined. That
//! is what makes `live-runs` observable: a ceiling that came back after each join would never be
//! reached by a parent spawning one at a time.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [count, spore, rest @ ..] = args.as_slice() else {
        println!("nursery: say COUNT SPORE [GRANT...] [-- CHILD ARGUMENT...]");
        return;
    };
    let count: usize = count.parse().unwrap_or(1);
    // Everything after `--` is the child's argument vector rather than this one's grant list,
    // which is how a test drives a child that takes arguments of its own.
    let (hand_on, child_args) = match rest.iter().position(|a| a == "--") {
        Some(at) => (&rest[..at], &rest[at + 1..]),
        None => (rest, &rest[rest.len()..]),
    };
    let hand_on: Vec<&str> = hand_on.iter().map(String::as_str).collect();

    let mut open = Vec::new();
    for n in 1..=count {
        let child = match microbe::guest::spawn(spore, &hand_on) {
            Ok(child) => child,
            Err(r) => {
                println!("open {} {}", n, microbe::guest::refusal_text(&r));
                return;
            }
        };

        if let Err(r) = child.start(child_args) {
            println!("start {} {}", n, microbe::guest::refusal_text(&r));
            return;
        }

        match child.join() {
            Ok(done) => {
                let said = String::from_utf8_lossy(&done.stdout);
                println!("child {}({}) said: {}", n, done.status, said.trim_end());
            }
            Err(r) => println!("join {} {}", n, microbe::guest::refusal_text(&r)),
        }
        open.push(child);
    }
}
