//! A microbe that tries to keep state, so a test can prove whether it manages to.
//!
//! The counter lives in a `static`, which in WebAssembly means linear memory. Whether it survives
//! from one call to the next is therefore not the guest's decision at all -- it depends entirely
//! on whether the host gave it the same instance again.

use std::sync::atomic::{AtomicU32, Ordering};

wit_bindgen::generate!({ world: "stateful", path: "wit", generate_all });

use exports::microbe_fixture::stateful::counter::Guest;

static CALLS: AtomicU32 = AtomicU32::new(0);

struct Fixture;

impl Guest for Fixture {
    fn bump() -> u32 {
        CALLS.fetch_add(1, Ordering::Relaxed) + 1
    }
}

export!(Fixture);
