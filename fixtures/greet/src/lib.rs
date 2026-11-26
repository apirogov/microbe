//! One microbe: one function, and nothing else at all.
//!
//! What a microbe is, with the WIT derived from the signature rather than written beside it.
//! The host reads `main`'s type and presents it: stdin is the argument, the result is stdout.
//! The environment still reaches it, because a projection is a presentation and never an
//! authority.

#[microbe::main]
fn greet(name: String) -> String {
    let greeting = std::env::var("GREETING").unwrap_or_else(|_| "hello".into());
    // `name` arrives as the whole of stdin, trailing newline and all, which a greeting does not
    // want in the middle of it.
    format!("{greeting}, {}!", name.trim_end())
}
