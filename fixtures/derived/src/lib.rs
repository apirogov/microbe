//! Two things at once.
//!
//! First, the plumbing for a guest that never writes a `.wit` file: the WIT is inline and comes
//! from a macro, and the component still ends up with a fully typed interface. `macro_rules!`
//! stands in for what a `#[microbe::compute]` attribute would derive from the real signature.
//!
//! Second, and less pleasant: `shout` returns `Result<Vec<String>, String>`, and growing a
//! collection drags in std's runtime, which imports the whole of WASI -- so this component is
//! refused as a computation even though nothing in it can observe the world. `measure`, which
//! allocates nothing on the way out, imports nothing at all. Ordinary Rust therefore cannot hold
//! to a literally empty import set, which is why the compute flavor needs an inert allowlist
//! rather than a count of zero.

macro_rules! microbe_compute {
    (wit: $wit:literal, world: $world:literal) => {
        wit_bindgen::generate!({ inline: $wit, world: $world, generate_all });
    };
}

microbe_compute!(
    wit: r#"
        package microbe:derived@0.1.0;
        interface api {
          record stats { words: u32, chars: u32 }
          shout: func(text: string, times: u32) -> result<list<string>, string>;
          measure: func(text: string) -> stats;
        }
        world microbe { export api; }
    "#,
    world: "microbe"
);

use exports::microbe::derived::api::{Guest, Stats};

struct Microbe;

impl Guest for Microbe {
    fn shout(text: String, times: u32) -> Result<Vec<String>, String> {
        if times == 0 {
            return Err("times must be at least 1".into());
        }
        Ok((0..times).map(|_| text.to_uppercase()).collect())
    }

    fn measure(text: String) -> Stats {
        Stats {
            words: text.split_whitespace().count() as u32,
            chars: text.chars().count() as u32,
        }
    }
}

export!(Microbe);
