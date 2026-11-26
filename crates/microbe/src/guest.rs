//! The guest side of microbe: what a program being sandboxed links against.
//!
//! **There is one way to write a microbe**, and it is [`macro@main`] on an ordinary Rust
//! function:
//!
//! ```ignore
//! #[microbe::main]
//! fn greet(name: String) -> String { format!("hello, {}!", name.trim_end()) }
//! ```
//!
//! What that function may reach is the grant's business and not the author's: `println!` reaches
//! the granted streams, `std::env::var` reaches the granted environment, `std::fs` reaches the
//! granted directories, and the host gates each of them. **How it is reached is the host's**,
//! read off the signature -- a pipe, a named typed call, a JSON document, three live stream
//! handles. One source, every presentation, and no second way of saying it.
//!
//! Three things the annotation does not cover, because they are not about being called:
//!
//! - [`granted`], [`image_digest`] and [`allowances`] -- `microbe:abi/introspect`, so a microbe
//!   can ask what it holds instead of discovering it by failing. There is no crates.io package
//!   for that interface, so without this crate an author would need a copy of the WIT, and a
//!   copy is a thing that drifts.
//! - [`exit`] -- a real numeric exit status. The `wasi:cli/exit` that std imports carries only
//!   success or failure, so `std::process::exit(3)` arrives at the host as plain failure.
//! - [`export_filter!`] -- what the streaming row of [`macro@main`] expands to. It is the
//!   underlying export rather than a second road, and an author reaches for it only to hand-write
//!   an `impl` the annotation would otherwise generate.
//!
//! The bindings are generated from the one `wit/`, in `crates/microbe/wit`. There is no copy here.

wit_bindgen::generate!({
    world: "guest",
    // The one `wit/`, owned by the `microbe` crate, not a copy.
    path: "wit",
    // Stream handles come from `wasip2` rather than being generated again here. One type family:
    // a guest mixing this crate's streams with that crate's would get two Rust types for one
    // resource and no way to pass either where the other is wanted.
    with: {
        "wasi:io/error@0.2.12": wasip2::io::error,
        "wasi:io/poll@0.2.12": wasip2::io::poll,
        "wasi:io/streams@0.2.12": wasip2::io::streams,
    },
    // This crate is a library, so the export side has to be invocable from the crate that
    // actually implements it. Without `pub_export_macro` the world's exports would be declared
    // by every crate that links this one, including the programs that export nothing.
    pub_export_macro: true,
    export_macro_name: "export_filter",
    default_bindings_module: "microbe::guest",
    generate_all,
});

pub use wit_bindgen;

/// Derives the WIT and the export from a plain Rust function. See the macro crate.
pub use microbe_macros::main;
pub use wasip2;
pub use wasip2::io::streams::{InputStream, OutputStream, StreamError};

/// Implement this and hand it to [`export_filter!`].
pub use exports::microbe::abi::tool::Guest as Filter;

/// The capabilities this run holds, by the names a grant uses -- `stdio`, `args`, `env`, `fs`,
/// `files`, `wall-clock`, `monotonic-clock`, `random`, `spawn`. Sorted.
///
/// A name here means the capability was granted, not that every use of it will succeed: `fs`
/// says some directory is reachable, and which ones is found by reaching for them.
pub fn granted() -> Vec<String> {
    self::microbe::abi::introspect::granted()
}

/// True if this run holds the named capability. The common shape of a question to [`granted`].
pub fn holds(capability: &str) -> bool {
    granted().iter().any(|c| c == capability)
}

/// The sha256 of the running image, lowercase hex with no prefix -- the same identity the host
/// and a run record name it by.
pub fn image_digest() -> String {
    self::microbe::abi::introspect::image_digest()
}

/// One limit this run is held to. `bound` absent means unbounded.
pub use self::microbe::abi::introspect::Allowance;

/// What this run is held to, sorted by quantity: `elapsed` in milliseconds, `fuel` in
/// instructions, `memory` in bytes.
///
/// **Bounds, never balances**, and durations, never instants -- so however often this is read it
/// tells no time.
pub fn allowances() -> Vec<Allowance> {
    self::microbe::abi::introspect::allowances()
}

/// The bound on one quantity, or `None` where it is unbounded or not reported.
pub fn allowance(quantity: &str) -> Option<u64> {
    allowances().into_iter().find(|a| a.quantity == quantity).and_then(|a| a.bound)
}

/// End the run with this exit status, which `std::process::exit` cannot carry.
///
/// Rust's std imports the `wasi:cli/exit` that takes a bare success-or-failure, so a status from
/// `std` arrives at the host as [`Exit::Failed`] with the number lost. This reaches the
/// `exit-with-code` the host also offers, and the number survives.
///
/// [`Exit::Failed`]: https://docs.rs/microbe
pub fn exit(status: u8) -> ! {
    wasip2::cli::exit::exit_with_code(status);
    // `exit-with-code` does not return, but its WIT signature cannot say so.
    unreachable!("exit-with-code returned")
}

/// A live child run, and why a spawn was refused. See [`spawn`].
pub use self::microbe::abi::spawn::{Child, Completion, Refusal};

/// Spawn a spore this run was offered, handing it the capabilities named.
///
/// **Authority only narrows.** A name this run does not hold comes back
/// [`Refusal::Denied`], and each capability the child receives carries this run's own
/// restriction of it -- so a microbe granted two environment variables cannot invent a third
/// for its child, whatever it passes here.
///
/// The spore is named, never pathed: what a run may bring into being was fixed by the launch
/// that offered it, and a name that was not offered is [`Refusal::UnknownSpore`].
///
/// ```ignore
/// let child = microbe::guest::spawn("formatter", &["files"])?;
/// child.start(&["--check".into()])?;
/// let done = child.join()?;
/// ```
///
/// Dropping the returned [`Child`] closes it: the run ends wherever it had got to, and its slot
/// comes back. A child is run by [`Child::join`], so one that is started and never joined never
/// runs.
pub fn spawn(spore: &str, grant: &[&str]) -> Result<Child, Refusal> {
    let grant: Vec<String> = grant.iter().map(|c| (*c).to_string()).collect();
    self::microbe::abi::spawn::open(spore, &grant)
}

/// How a refusal reads, for a microbe that reports why it could not delegate.
pub fn refusal_text(r: &Refusal) -> String {
    match r {
        Refusal::Denied(what) => format!("denied: {what}"),
        Refusal::Exhausted(q) => format!("exhausted: {q}"),
        Refusal::UnknownSpore(n) => format!("unknown-spore: {n}"),
        Refusal::PreconditionFailed(m) => format!("precondition-failed: {m}"),
        Refusal::Failed(m) => format!("failed: {m}"),
    }
}
