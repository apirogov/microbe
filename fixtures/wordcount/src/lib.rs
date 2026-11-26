//! Compute-flavor fixture: a pure typed function with no authority whatsoever.
//!
//! Nothing here can reach outside its own arguments -- no clock, no files, no streams -- which is
//! what lets the host promise that two identical calls give identical answers.

wit_bindgen::generate!({
    world: "wordcount",
    path: "wit",
    generate_all,
});

use exports::microbe_fixture::wordcount::counter::{Failure, Guest, Stats};

struct Fixture;

impl Guest for Fixture {
    fn count(text: String) -> Result<Stats, Failure> {
        if text.is_empty() {
            return Err(Failure::EmptyInput);
        }
        let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
        if chars > 1_000_000 {
            return Err(Failure::TooLong(chars));
        }
        Ok(Stats {
            words: u32::try_from(text.split_whitespace().count()).unwrap_or(u32::MAX),
            chars,
            lines: u32::try_from(text.lines().count()).unwrap_or(u32::MAX),
        })
    }
}

export!(Fixture);
