//! What a capability answers when it was not granted.
//!
//! **Every capability has an empty state, and withholding one hands that over.** Most need no
//! code: ungranted streams are not wired, an ungranted environment is an empty list, an ungranted
//! filesystem has no preopens. Three do, because the interface returns a value with no "nothing"
//! in it -- a clock gives you an instant whatever you do, and a generator gives you bytes.
//!
//! So the empty state for those is a value that **conveys nothing about the world**. Which value
//! is the *operator's* to choose: the alternative is a constant written here by whoever happened
//! to write the line, which is the wrong party deciding and invisible to everyone who cares. It
//! is launch configuration rather than part of the grant -- the grant says a capability is
//! withheld, this says what the run sees instead, exactly as `--env NAME=VALUE` supplies a value
//! for a name the grant allows.
//!
//! The operator says it through the capability's own key, [`crate::caps::CLOCK_AT`] and
//! [`crate::caps::SEED`], because a stand-in is launch data like any other. It was a
//! `Substitutes { clock_at, seed }` on every `ProcessRequest`: two capabilities named in a
//! struct every run carries, and nowhere for a fourth to say anything.
//!
//! A run that was handed substitutes for all three is **reproducible**: the same image, the same
//! inputs and the same substitutes give the same run. That is the determinism the compute flavour
//! gets by having no imports at all, reached by the process flavour through the same door.
//!
//! **A fixed generator is not entropy**, and that is the point: a microbe that needed randomness
//! and was not granted it is broken either way, and this way the audit says so and the record
//! says what it got.
//!
//! # Why a constant is the rare case rather than the pattern
//!
//! What a withheld capability answers is decided by the shape of its interface, and there are
//! three shapes:
//!
//! | the interface | withheld answers | needs a constant |
//! | --- | --- | --- |
//! | hands out handles, or a list of them | none, or the empty list | no |
//! | returns `result<T, error>` with a `denied` case | `denied` | no |
//! | returns a bare value with no failure case | a constant | **yes** |
//!
//! Streams, preopens and the environment are the first row: there is nothing to hand over.
//! Anything microbe designs itself is the second, because `docs/spec.md`'s L2 requires every
//! microbe-owned capability function to carry a `denied` case -- so a `git` or a `log` capability
//! needs nothing here, and neither will the network.
//!
//! The third row is two WASI interfaces that forgot to have a failure case, and the constant
//! exists for exactly them. It is a compatibility wart rather than the general mechanism, which
//! is worth knowing before reaching for it again.

use std::time::Duration;

use wasmtime_wasi::{HostMonotonicClock, HostWallClock};

/// A wall clock stopped at a chosen instant.
///
/// The resolution it reports is a second: claiming nanosecond precision on a clock that never
/// moves would invite a guest to measure with it.
pub struct FixedWallClock(pub Duration);

impl HostWallClock for FixedWallClock {
    fn resolution(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn now(&self) -> Duration {
        self.0
    }
}

/// A monotonic clock that never advances.
///
/// It takes no operator value, because every instant it could report is the same claim: that no
/// time passed. A guest spinning until this moves spins forever, and is stopped by the wall-clock
/// and fuel budgets, which are the operator's and apply whatever the guest believes about time.
pub struct FrozenMonotonicClock;

impl HostMonotonicClock for FrozenMonotonicClock {
    fn resolution(&self) -> u64 {
        1_000_000_000
    }

    fn now(&self) -> u64 {
        0
    }
}

/// The same bytes every run, from the operator's seed.
///
/// Not a security feature and not pretending to be: it is the empty state of a capability, the
/// way an empty environment is.
pub fn seeded_random(seed: u64) -> impl rand::Rng + Send + 'static {
    use rand::SeedableRng;
    rand::rngs::StdRng::seed_from_u64(seed)
}
