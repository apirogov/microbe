//! Calls an interface microbe has never heard of, answered by a capability an embedder added.
//!
//! Every other fixture reaches for something this host ships. This one reaches for
//! `acme:greet/greeter`, which exists only because a test installed a capability that provides
//! it -- so if this prints a greeting, a plugin answered a guest's call.

wit_bindgen::generate!({
    world: "plugged",
    path: "wit",
    generate_all,
});

use acme::greet::greeter;

fn main() {
    let who = std::env::args().nth(1).unwrap_or_else(|| "world".into());
    println!("{}", greeter::greet(&who));
}
