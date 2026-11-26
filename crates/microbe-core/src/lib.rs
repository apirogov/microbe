//! The core: the algebra of authority, and the state machine it drives.
//!
//! This is **product code and the only copy of it**. `microbe` decides every capability
//! check here and runs every tree here; it does not hold a second reading of either. The spec's
//! section 4 and section 7 land in one place, so a rule cannot be right in one of them and wrong
//! in the other.
//!
//! It depends on nothing, and must not gain a dependency on `wasmtime` or on `microbe`.
//! That is not purity: it is what lets the theorems below be property-tested at the speed of a
//! data structure, with no runtime to stand up, and it is why the state machine can be hammered
//! by generated sequences rather than by a handful of examples.
//!
//! # What maps to what
//!
//! | spec | here | what it carries |
//! | --- | --- | --- |
//! | §4 catalogue | [`shape`] | the shapes, each a bounded meet-semilattice, with its top and bottom |
//! | §4 grant, D25 | [`grant`] | one meet over the union of names; silence never widens |
//! | §4 R6 | [`grant::permits`] | the demand-fits form, from which monotonicity follows |
//! | §5 R3 | [`token`] | the four refusal tokens, and what each names |
//! | §6 | [`quantity`] | the three kinds, and which are reservable |
//! | §7 state | [`config`] | the configuration and its meters |
//! | §7 transitions | [`transition`] | the transitions, with every guard named where it is enforced |
//! | §7 theorems | [`theorem`] | T1--T4, T7 and T8, checkable after any transition |
//!
//! **The prose is still the authority on what these mean.** Where this crate and `docs/model/`
//! disagree about a rule, the prose is right and this crate is the bug report. What the product
//! owns is the *shape* of the API -- what is a type, what a function returns, what the caller is
//! handed on a refusal.
//!
//! # What a green suite here does not cover
//!
//! - **A1 (sole channel)** and **A3 (fidelity).** Not checkable here at any time: they are
//!   properties of the isolation mechanism, which lives in `microbe`. R11 and R12 make them
//!   a realization's to establish.
//! - **T5 (containment)**, which rests on A1 and A3 and so inherits their status.
//! - **§1's purpose and §3's trust argument.** Claims about what the system is for and who is
//!   trusted; no state moves, so there is nothing to run.
//!
//! # Mutation-verified
//!
//! A green suite is evidence of nothing until some case has been made to fail. Each of these was
//! broken in a scratch copy and the named test went red:
//!
//! | rule broken | caught by |
//! | --- | --- |
//! | `admit` checks a reservation against the raw balance, not what the cost leaves | `a_spawn_cannot_reserve_the_balance_its_own_cost_needs`, `every_theorem_survives_every_sequence` |
//! | `release` drops its per-run check (G5) | `every_theorem_survives_every_sequence`, `the_root_takes_everything_with_it` |
//! | `terminate` settles shallowest first | `a_grandchilds_spending_is_credited_all_the_way_up` |
//! | `terminate` skips settling the dying subtree's calls | `the_root_takes_everything_with_it` |
//! | a run holding its own meter spends against its parent's (the drawers rule's interference) | `every_theorem_survives_every_sequence` |
//! | `admit` reads a root's inherited point from `runs` and not `operator_point` | `a_silent_root_takes_the_operator_point`, and both property tests |
//! | `admit` stops refusing a root's stated point that is past the operator's | both property tests |
//!
//! `tests/algebra.rs` holds section 4's laws, checked over generated universes rather than over a
//! fixed set, which is what makes them laws rather than examples.

pub mod config;
pub mod grant;
pub mod quantity;
pub mod shape;
pub mod spore;
pub mod theorem;
pub mod token;
pub mod transition;
