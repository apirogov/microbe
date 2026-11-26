//! The microbe host: loads microbe images and runs them under brokered authority.
//!
//! A *microbe image* is one WebAssembly component. The host decides what that component can
//! reach: an image declares the capabilities it may request, a launch decides which of those
//! are actually granted, and everything not granted is refused: an image sees no files, no
//! sockets, no streams, not even an environment variable, unless a grant says so.
//!
//! **Every capability has an empty state, and withholding one hands that over.** Mostly there is
//! nothing to hand: no streams are wired, the environment is an empty list, there are no
//! preopens. A clock and a random generator answer whatever you do, so theirs is a value that
//! conveys nothing -- a clock frozen at the epoch, a fixed stream of bytes ([`ungranted`]). One
//! rule rather than a list of which capability fails how.
//!
//! Two consequences worth knowing. A run granted neither clock nor randomness is **reproducible**,
//! which is the determinism the compute flavour gets by having no imports at all. And no
//! capability implies another: `std::fs` imports the wall clock for file timestamps, but a run
//! granted a directory and no clock reads real files whose timestamps are simply constant.
//!
//! This crate is the product; the `microbe` binary (the `cli` feature, `src/main.rs`) is a thin
//! front end over it. The entry point is [`Runtime`], which owns the compilation engine and is cheap to share across many runs.
//!
//! # What a green suite here does not cover
//!
//! `microbe-core` carries the same section, and between them they say where the evidence stops.
//! This one matters more, because what core cannot establish it leaves to **this crate**:
//!
//! - **A1 (sole channel)** and **A3 (fidelity)**, which core states are "a realization's to
//!   establish" -- R11 and R12. `tests/containment.rs` establishes containment for `fs` against
//!   `cap-std`: symlinks out, `..` traversal, absolute host paths, and a read-only mount refusing
//!   every way of changing it, each with a control. **Nothing establishes it for any other
//!   capability.** What that would take, per capability, is unenumerated.
//! - **T5 (containment)** rests on both and inherits their status.
//! - **D31's second clause** -- a handle may appear as an argument only to the capability that
//!   issued it -- is enforced nowhere, which is a known gap. `call` step 3 and
//!   G10 enforce parentage and liveness; nothing refuses a handle passed to a different
//!   capability.
//!
//! # Mutation-verified
//!
//! A green suite is evidence of nothing until some case has been made to fail. Each of these was
//! broken in a scratch copy and the named case went red. **This list is short, and its shortness
//! is the point**: it names what has been checked that way and not what is tested.
//!
//! | rule broken | caught by |
//! | --- | --- |
//! | `RunRecord::of` skips a capability's [`capability::Capability::input`] | `an_embedder_capability_records_what_it_was_handed`, uniquely |
//! | a capability that declines to be recorded records anyway | `a_capability_can_hold_something_the_record_does_not_carry`, uniquely |
//! | a substitute is recorded for a capability that *was* granted | `a_substitute_is_recorded_only_for_a_capability_that_was_withheld`, and the CLI's granted-clock case |
//! | `env` stops resolving against the manifest | six cases, across `declared`, `manifest` and the profile tests |
//! | a synthesised directory is dropped before the run instead of kept | three of `files.rs`'s nine |
//! | `Config::applicable` stops reaching past one hop | `a_grandchilds_spending_is_credited_all_the_way_up`, uniquely |
//!
//! And one **negative result**, which is the more useful kind: mutating `binding_bound` survived
//! the whole spawn suite. It validates a child's *stated* bound and nothing charges through it --
//! charging goes through `Config::applicable` -- so a suite that looked like it covered the rule
//! covered a different one. The lesson generalises: where two mechanisms could enforce the same
//! property, a green suite does not say which one it is holding.

#[cfg(not(target_arch = "wasm32"))]
pub mod capability;
#[cfg(not(target_arch = "wasm32"))]
pub mod caps;
#[cfg(not(target_arch = "wasm32"))]
pub mod compute;
#[cfg(not(target_arch = "wasm32"))]
pub mod ctx;
#[cfg(not(target_arch = "wasm32"))]
pub mod declared;
#[cfg(not(target_arch = "wasm32"))]
pub mod drive;
#[cfg(not(target_arch = "wasm32"))]
pub mod engine;
#[cfg(not(target_arch = "wasm32"))]
pub mod entry;
#[cfg(not(target_arch = "wasm32"))]
pub mod image;
#[cfg(not(target_arch = "wasm32"))]
pub mod introspect;
#[cfg(not(target_arch = "wasm32"))]
pub mod limits;
#[cfg(not(target_arch = "wasm32"))]
pub mod live;
#[cfg(not(target_arch = "wasm32"))]
pub mod manifest;
#[cfg(not(target_arch = "wasm32"))]
pub mod pipe;
#[cfg(not(target_arch = "wasm32"))]
pub mod pipeline;
#[cfg(not(target_arch = "wasm32"))]
pub mod policy;
#[cfg(not(target_arch = "wasm32"))]
pub mod process;
#[cfg(not(target_arch = "wasm32"))]
pub mod record;
#[cfg(not(target_arch = "wasm32"))]
pub mod reflect;
#[cfg(not(target_arch = "wasm32"))]
pub mod shape;
#[cfg(not(target_arch = "wasm32"))]
pub mod spawn;
#[cfg(not(target_arch = "wasm32"))]
pub mod tree;
#[cfg(not(target_arch = "wasm32"))]
pub mod typed;
#[cfg(not(target_arch = "wasm32"))]
pub mod ungranted;
#[cfg(not(target_arch = "wasm32"))]
pub mod value;

#[cfg(not(target_arch = "wasm32"))]
pub use capability::{Cap, Capability, Registry};
#[cfg(not(target_arch = "wasm32"))]
pub use compute::{ComputeOutcome, ComputeRequest, Entry};
#[cfg(not(target_arch = "wasm32"))]
pub use engine::{Pool, Runtime, RuntimeBuilder};
#[cfg(not(target_arch = "wasm32"))]
pub use image::Image;
#[cfg(not(target_arch = "wasm32"))]
pub use limits::Limits;
#[cfg(not(target_arch = "wasm32"))]
pub use manifest::Manifest;
#[cfg(not(target_arch = "wasm32"))]
pub use policy::{Policy, Verdict};
#[cfg(not(target_arch = "wasm32"))]
pub use process::{
    Exit, FileMount, Mount, Offers, ProcessOutcome, ProcessRequest, SporeOffer, Stdin, Stdout,
};
#[cfg(not(target_arch = "wasm32"))]
pub use reflect::ExportedFunc;
#[cfg(not(target_arch = "wasm32"))]
pub use typed::{TypedOutcome, TypedRequest};
#[cfg(not(target_arch = "wasm32"))]
pub use value::Signature;

/// The guest side: what a microbe links against. On every target, so an editor analysing a
/// microbe for the host still resolves it; only the runtime above is host-only.
pub mod guest;
/// Derives a microbe's WIT and export from a plain Rust function. See [`guest`].
pub use guest::main;
