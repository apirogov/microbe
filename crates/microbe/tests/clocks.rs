//! What a withheld clock does to a run that waits on it.
//!
//! **Withheld, a capability answers with nothing** -- that is the one rule for every capability,
//! and for `monotonic-clock` it means a clock frozen at the epoch. The consequence is not
//! obvious and is worth pinning: a guest that sleeps does not block, it returns at once.
//!
//! That is the better of the two failure modes -- a frozen clock that *blocked* would hang a run
//! until its deadline, reachable by nobody -- but it is still a trap for the one program that
//! most wants to sleep. A retry loop that backs off against a rate limit becomes a loop that
//! does not back off, and spends its whole budget as fast as it can.
//!
//! The answer is not to change what a withheld clock does. It is that a microbe which must pace
//! itself declares `monotonic-clock` **required** in its manifest, so a launch that withholds it
//! is refused outright rather than silently running something else.

use microbe::{Policy, ProcessRequest, Runtime, Stdout};

async fn nap(policy: Policy, ms: &str) -> String {
    let rt = Runtime::new().expect("building the runtime");
    let image = rt.load_file(microbe_fixtures::fixture("napping")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec![ms.to_string()],
                policy,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    out.stdout_utf8().into_owned()
}

fn speaking() -> Policy {
    Policy::pure().with_stdio().with_args()
}

/// The elapsed figure a `napping` run reported, in milliseconds.
fn woke_after(said: &str) -> u64 {
    said.lines()
        .find_map(|l| l.trim().strip_prefix("woke after "))
        .and_then(|l| l.strip_suffix("ms"))
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no elapsed figure in {said:?}"))
}

/// **Granted the clock, a guest sleeps.** The control: without it the case below would be
/// measuring a sleep that never worked rather than one a withheld capability defeated.
#[tokio::test]
async fn a_run_granted_the_clock_sleeps_for_as_long_as_it_asked() {
    let said = nap(speaking().granting("monotonic-clock"), "150").await;
    let slept = woke_after(&said);
    assert!(slept >= 140, "asked for 150ms and got {slept}ms: {said}");
}

/// **Withheld, no time passes as far as the guest can tell.** Which is all this says: `slept`
/// is read off the frozen clock, so it is zero whatever the sleep did.
///
/// The case used to be named for the claim that the sleep returns at once, and asserted this.
/// The claim is false and the assertion could not have caught it:
/// `wasmtime_wasi`'s `subscribe_duration` is a real `tokio` sleep and never reads the host
/// clock, so a withheld clock makes elapsed time **unmeasurable**, not instantaneous. The case
/// below measures that.
#[tokio::test]
async fn a_withheld_clock_measures_no_time_passing() {
    let said = nap(speaking(), "150").await;
    let slept = woke_after(&said);
    assert_eq!(slept, 0, "a frozen clock measured time passing: {said}");
}

/// **And the sleep still takes the time it asked for**, which is the opposite of what this file
/// used to say.
///
/// It matters for what a withheld clock does to a microbe. A backoff still backs off -- it
/// simply cannot tell. What breaks is any loop shaped `while start.elapsed() < budget`, which
/// never terminates, and which fuel cannot stop because it blocks in a host call and executes
/// nothing. The wall-clock deadline is what ends it.
#[tokio::test]
async fn a_withheld_clock_does_not_make_the_sleep_instant() {
    // Warm the compile first, or it lands in whichever run goes first and swamps what is being
    // measured. The first version of this case put it in the short one and read the difference
    // as zero.
    nap(speaking(), "0").await;

    // Then the long nap against a short one, both withheld: the difference is what the host
    // really waited, with the launch cost in both and so out of the comparison.
    let brief = std::time::Instant::now();
    nap(speaking(), "0").await;
    let brief = brief.elapsed();

    let long = std::time::Instant::now();
    nap(speaking(), "600").await;
    let long = long.elapsed();

    let waited = long.saturating_sub(brief);
    assert!(
        waited >= std::time::Duration::from_millis(400),
        "a 600ms sleep under a frozen clock took {waited:?} longer than a 0ms one, so it did \
         return early after all"
    );
}

/// **A run blocked in a host call is stopped by the wall clock, not only a spinning one.**
///
/// Two bounds exist and they catch different things. The epoch deadline interrupts a guest that
/// is *executing*; a guest waiting on the host is not executing, so the epoch never fires for it
/// and the outer timeout is the whole of what stops it. `process.rs` says so in a comment and
/// nothing tested it -- and a capability whose job is to wait on something slow, which is every
/// capability that reaches the network, takes exactly this path.
///
/// The write end is held for the duration, so the guest's read never reaches end-of-input and
/// never returns. Dropping it would close the pipe and make this a test of end-of-stream.
#[tokio::test]
async fn a_run_blocked_in_a_host_call_is_stopped_by_the_wall_clock() {
    use std::time::{Duration, Instant};

    let rt = Runtime::new().expect("building the runtime");
    let image = rt.load_file(microbe_fixtures::fixture("streams")).unwrap();

    // Held, not dropped: nothing is ever written and the stream is never closed.
    let (_write, read) = microbe::live::pipe();

    let wall = Duration::from_millis(200);
    let began = Instant::now();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                policy: speaking(),
                stdin: microbe::Stdin::Pipe(read),
                stdout: Stdout::Capture,
                limits: microbe::Limits { wall, ..Default::default() },
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");
    let took = began.elapsed();

    assert_eq!(out.exit, microbe::Exit::Timeout, "a blocked run was not stopped");
    assert!(
        took < wall * 20,
        "it was stopped after {took:?}, which is not the {wall:?} budget doing it"
    );
}
