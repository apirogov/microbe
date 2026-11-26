//! A randomized walk over the transitions, asserting **every theorem after every step**.
//!
//! This is the test that earns the crate. The defects this session's reviews found by hand were
//! each two transitions long: a parent with one `runs spawned` left and a child reserving
//! exactly one; a grandchild spending before its parent dies. A walk finds that shape in
//! milliseconds and keeps finding it.
//!
//! A refusal or a guard violation is a legitimate outcome and is ignored -- what is asserted is
//! that the configuration is sound **whatever** the answer was, which is the claim T1 makes.

mod common;

use common::*;
use microbe_core::config::{Config, OPERATOR, RunId};
use microbe_core::grant::{Grant, Operation};
use microbe_core::quantity::{ELAPSED, FUEL, LIVE_RUNS, MEMORY, RUNS_SPAWNED, SPAWN};
use microbe_core::shape::Amount;
use microbe_core::theorem;
use microbe_core::transition as t;
use proptest::prelude::*;

const MOUNTS: [&str; 3] = ["/", "/data", "/data/x"];
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
enum Act {
    /// A delegation, with each bound either stated or left silent -- the choice that decides
    /// whether it reserves or pools.
    Spawn {
        from: usize,
        tokens: Option<u64>,
        fuel: Option<u64>,
        mem: Option<u64>,
        runs: Option<u64>,
        live: Option<u64>,
        secs: Option<u64>,
        /// A narrowed `fs` mount, so `permits` and `caps_le` compare something other than top.
        mount: Option<&'static str>,
        /// Whether the spore *requires* `fs`, the only route to `precondition-failed`.
        needs_fs: bool,
        /// Whether the request also names a capability nothing installs. Admission must refuse it,
        /// and T8 is the claim that it does: without this the walk never builds a grant that could
        /// name an uninstalled capability, so T8's checker has nothing to be wrong about.
        rogue: bool,
    },
    Call {
        from: usize,
    },
    SpendOnMeter {
        from: usize,
        amount: u64,
    },
    Take {
        from: usize,
        amount: u64,
    },
    Release {
        from: usize,
        amount: u64,
    },
    /// Any run reaching for any other's handle, which G10 must refuse unless it spawned it.
    CallRun {
        from: usize,
        target: usize,
    },
    /// `start` and `join` separately, not only fused as `CallRun`, so that `join`'s own G10 check
    /// is reached on a step of its own; fused, it never is.
    Start {
        from: usize,
        target: usize,
    },
    Join {
        from: usize,
        target: usize,
    },
    Close {
        from: usize,
        target: usize,
    },
    /// `fuel` passes through no call, so nothing else in this walk moves it.
    BurnFuel {
        from: usize,
        amount: u64,
    },
    /// A call whose operation demands something of a narrowing field -- the only route to `denied`
    /// from an ordinary call.
    ReadFs {
        from: usize,
        path: &'static str,
    },
    Terminate {
        run: usize,
    },
    Tick(u64),
    /// A second root, admitted by the operator rather than by a run. Without it the walk never
    /// exercised a tree with more than one root, so the operator's own meters were never competed
    /// for and `terminate`'s re-attribution never had the operator as its destination.
    SpawnRoot {
        tokens: Option<u64>,
        runs: Option<u64>,
        live: Option<u64>,
        /// An elapsed bound a ROOT states, which is the only way the operator's own point is ever
        /// compared against anything. Without it `admit`'s refusal against `point(operator)` --
        /// T7's base case, and where the live deadline bug sat -- is unreachable in the walk.
        secs: Option<u64>,
        /// As `Spawn`'s, but at a ROOT, where the parent is the operator. This is the only act that
        /// puts an uninstalled name against the OPERATOR's capability half, which is what **T8**
        /// and T4's operator edge are about; the same name below a run is caught by T4's run edge
        /// first and says nothing about either.
        rogue: bool,
    },
}

fn act() -> impl Strategy<Value = Act> {
    let b = || prop::option::of(0u64..40);
    prop_oneof![
        8 => (
            (0usize..8, b(), b(), b()),
            prop::option::of(0u64..4),
            prop::option::of(0u64..4),
            prop::option::of(0u64..30),
            prop::option::of(prop::sample::select(&MOUNTS[..])),
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(
                |((from, tokens, fuel, mem), runs, live, secs, mount, needs_fs, rogue)| {
                    Act::Spawn {
                        from, tokens, fuel, mem, runs, live, secs, mount, needs_fs, rogue,
                    }
                },
            ),
        6 => (0usize..8).prop_map(|from| Act::Call { from }),
        5 => (0usize..8, 0u64..60).prop_map(|(from, amount)| Act::SpendOnMeter { from, amount }),
        4 => (0usize..8, 0u64..30).prop_map(|(from, amount)| Act::Take { from, amount }),
        4 => (0usize..8, 0u64..30).prop_map(|(from, amount)| Act::Release { from, amount }),
        5 => (0usize..8, 0usize..8).prop_map(|(from, target)| Act::CallRun { from, target }),
        4 => (0usize..8, 0usize..8).prop_map(|(from, target)| Act::Start { from, target }),
        4 => (0usize..8, 0usize..8).prop_map(|(from, target)| Act::Join { from, target }),
        3 => (0usize..8, 0usize..8).prop_map(|(from, target)| Act::Close { from, target }),
        4 => (0usize..8, 0u64..40).prop_map(|(from, amount)| Act::BurnFuel { from, amount }),
        4 => (0usize..8, prop::sample::select(&MOUNTS[..]))
            .prop_map(|(from, path)| Act::ReadFs { from, path }),
        3 => (0usize..8).prop_map(|run| Act::Terminate { run }),
        2 => (1u64..10).prop_map(Act::Tick),
        3 => (
            prop::option::of(0u64..40),
            prop::option::of(0u64..4),
            prop::option::of(0u64..4),
            // Spans the operator's own point, so both sides of `admit`'s comparison against it are
            // reached: a root below it is admitted, one above it is refused.
            prop::option::of(0u64..900),
            any::<bool>(),
        )
            .prop_map(|(tokens, runs, live, secs, rogue)| Act::SpawnRoot {
                tokens,
                runs,
                live,
                secs,
                rogue,
            }),
    ]
}

fn nth_run(cfg: &Config, i: usize) -> Option<RunId> {
    let ids: Vec<RunId> = cfg.runs.keys().copied().collect();
    if ids.is_empty() { None } else { Some(ids[i % ids.len()]) }
}

/// The run whose act this is, where the step has one.
///
/// Section 7's **drawers rule** is a claim about who may lower a meter, so checking it needs to know who acted. The
/// transitions themselves never carry this -- they take the acting run as an argument and forget
/// it -- which is why the harness has to recover it rather than read it off the configuration.
fn actor(cfg: &Config, a: &Act) -> Option<RunId> {
    match a {
        Act::SpawnRoot { .. } => Some(OPERATOR),
        Act::Spawn { from, .. }
        | Act::Call { from, .. }
        | Act::SpendOnMeter { from, .. }
        | Act::Take { from, .. }
        | Act::Release { from, .. }
        | Act::BurnFuel { from, .. }
        | Act::ReadFs { from, .. } => nth_run(cfg, *from),
        // `None` is the stronger assertion, not a gap: it says NO balance may fall at this step.
        // `release` only returns value; `terminate` only returns value and its nominee is gone from
        // the configuration by the time the check runs, leaving a stub path that would excuse
        // anything the operator's meters did. `CallRun` and `Close` join them because section 7
        // says `start` and `join` move no meter term and `close` IS `terminate` -- and nominating
        // their caller excused exactly that: a `start` that spent a token passed the whole suite
        // while these two named an actor.
        Act::Terminate { .. }
        | Act::CallRun { .. }
        | Act::Start { .. }
        | Act::Join { .. }
        | Act::Close { .. }
        | Act::Tick(_) => None,
    }
}

/// Every meter in the configuration, with its balance, keyed by holder and quantity.
fn balances(cfg: &Config) -> BTreeMap<(RunId, String), u64> {
    // Read off `all_meters` rather than a list of quantity names: a reservable quantity added to
    // the declarations would otherwise sit silently outside the check, and nothing would say so.
    cfg.all_meters().map(|(r, q, m)| ((r, q.to_string()), m.balance)).collect()
}

/// Whether `holder`'s meter for `q` takes `d`'s spending -- section 7's **drawers**: the holder,
/// and every descendant below it left silent on `q`.
///
/// Written from the definition in the prose and off `path` and `meter`, never off `applicable`:
/// `applicable` is the function that decides which meter an act reaches, so asking it to confirm
/// the act reached the right meter would be the check agreeing with itself.
fn is_drawer(cfg: &Config, d: RunId, holder: RunId, q: &str) -> bool {
    // `path` is root-first, so walk it backwards: from `d` upward, stopping at the nearest meter.
    for x in cfg.path(d).into_iter().rev() {
        if x == holder {
            return true;
        }
        if cfg.meter(x, q).is_some() {
            return false; // a nearer meter takes it; the chain stops here
        }
    }
    false
}

/// **The drawers rule, as the differential claim it actually is.**
///
/// The rule says a meter's balance falls only by an act of one of its drawers. `theorem.rs` can
/// only check the static half -- that a run with a stated bound holds a meter opened at it --
/// because one configuration does not say who moved anything. So the harness checks the other
/// half, which is the one with content.
///
/// All four ways a balance falls are acts of a drawer: a drawer's `spend`, the hold its `call`
/// takes, its `take` of a ceiling, and the delegation hold `admit` takes out of the **parent's**
/// applicable meter -- the parent being the one acting there, and a drawer of its own meter. The
/// child a delegation hold is taken *for* is not a drawer, which is why the claim is about who
/// acts and not about who benefits.
fn only_a_drawer_lowers_a_meter(
    cfg: &Config,
    before: &BTreeMap<(RunId, String), u64>,
    after: &BTreeMap<(RunId, String), u64>,
    acted: Option<RunId>,
) -> Result<(), String> {
    for (key, &was) in before {
        let Some(&now) = after.get(key) else { continue }; // the meter is gone, not lowered
        if now >= was {
            continue;
        }
        let (holder, q) = key;
        let Some(a) = acted else {
            return Err(format!("drawers: {holder}'s {q} fell with no run acting"));
        };
        if !is_drawer(cfg, a, *holder, q) {
            return Err(format!(
                "drawers: {holder}'s {q} fell from {was} to {now}, and {a} is no drawer of it"
            ));
        }
    }
    Ok(())
}

fn chat() -> Operation {
    Operation { cap: "chat".into(), name: "complete".into(), demands: BTreeMap::new() }
}

fn apply(cfg: &mut Config, a: &Act) {
    match a {
        Act::Spawn { from, tokens, fuel, mem, runs, live, secs, mount, needs_fs, rogue } => {
            let Some(r) = nth_run(cfg, *from) else { return };
            let mut g = Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat");
            g = match mount {
                Some(path) => g.with_cap("fs", common::mount(path)),
                None => g.with_bare_cap("fs"),
            };
            if *rogue {
                g = g.with_bare_cap(common::ROGUE);
            }
            for (q, v) in [
                (TOKENS, tokens),
                (FUEL, fuel),
                (MEMORY, mem),
                (RUNS_SPAWNED, runs),
                (LIVE_RUNS, live),
                (ELAPSED, secs),
            ] {
                if let Some(n) = v {
                    g = g.with_bound(q, Amount::Finite(*n));
                }
            }
            // The spore declares the rogue name when the request carries it, so the declarations
            // check passes and the AUTHORITY check is what refuses -- the edge T8 stands on.
            let s = match (*needs_fs, *rogue) {
                (true, _) => spore_needing_fs("s"),
                (false, true) => common::spore_naming_rogue("s"),
                (false, false) => spore("s"),
            };
            let _ = t::open(cfg, r, "s", &s, &g);
        }
        Act::SpawnRoot { tokens, runs, live, secs, rogue } => {
            let mut g = Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat");
            if *rogue {
                g = g.with_bare_cap(common::ROGUE);
            }
            for (q, v) in
                [(TOKENS, tokens), (RUNS_SPAWNED, runs), (LIVE_RUNS, live), (ELAPSED, secs)]
            {
                if let Some(n) = v {
                    g = g.with_bound(q, Amount::Finite(*n));
                }
            }
            let s = if *rogue { common::spore_naming_rogue("r") } else { spore("r") };
            let _ = t::admit(cfg, OPERATOR, &s, &g);
        }
        Act::Call { from } => {
            let Some(r) = nth_run(cfg, *from) else { return };
            let _ = t::call(cfg, r, &chat());
        }
        Act::SpendOnMeter { from, amount } => {
            let Some(r) = nth_run(cfg, *from) else { return };
            let _ = t::spend(cfg, r, TOKENS, *amount);
        }
        Act::Take { from, amount } => {
            if let Some(r) = nth_run(cfg, *from) {
                let _ = t::take(cfg, r, MEMORY, *amount);
            }
        }
        Act::Release { from, amount } => {
            if let Some(r) = nth_run(cfg, *from) {
                let _ = t::release(cfg, r, MEMORY, *amount);
            }
        }
        Act::CallRun { from, target } => {
            if let (Some(r), Some(x)) = (nth_run(cfg, *from), nth_run(cfg, *target)) {
                // `call_run` is `start` then `join`, and G10 is the only guard either carries, so
                // whether the target was left working by an earlier `Start` decides nothing.
                let allowed = cfg.runs[&x].parent == r && cfg.runs[&r].grant.holds_cap(SPAWN);
                let out = t::call_run(cfg, r, x, vec!["a".into()]);
                // G10 is the whole of non-transferability, so it is asserted on every step and
                // not only in a hand-built case: no run reaches one it did not spawn, ever.
                assert_eq!(out.is_ok(), allowed, "G10: {r} -> {x}");
            }
        }
        // `start` and `join` carry G10 and nothing else: section 7 gives them no other guard, so
        // whether the target is already working decides nothing. Asserting the outcome on every
        // step is what reaches both.
        Act::Start { from, target } => {
            if let (Some(r), Some(x)) = (nth_run(cfg, *from), nth_run(cfg, *target)) {
                let mine = cfg.runs[&x].parent == r && cfg.runs[&r].grant.holds_cap(SPAWN);
                let out = t::start(cfg, r, x, vec!["a".into()]);
                assert_eq!(out.is_ok(), mine, "G10 is the whole guard on start: {r} -> {x}");
            }
        }
        Act::Join { from, target } => {
            if let (Some(r), Some(x)) = (nth_run(cfg, *from), nth_run(cfg, *target)) {
                let mine = cfg.runs[&x].parent == r && cfg.runs[&r].grant.holds_cap(SPAWN);
                let out = t::join(cfg, r, x);
                assert_eq!(out.is_ok(), mine, "G10 is the whole guard on join: {r} -> {x}");
            }
        }
        Act::Close { from, target } => {
            if let (Some(r), Some(x)) = (nth_run(cfg, *from), nth_run(cfg, *target)) {
                let allowed = cfg.runs[&x].parent == r && cfg.runs[&r].grant.holds_cap(SPAWN);
                assert_eq!(t::close(cfg, r, x).is_ok(), allowed, "G10: {r} closes {x}");
                if allowed {
                    assert!(!cfg.runs.contains_key(&x), "close ends it");
                }
            }
        }
        Act::BurnFuel { from, amount } => {
            if let Some(r) = nth_run(cfg, *from) {
                let _ = t::spend(cfg, r, FUEL, *amount);
            }
        }
        Act::ReadFs { from, path } => {
            if let Some(r) = nth_run(cfg, *from) {
                let op = microbe_core::grant::Operation {
                    cap: "fs".into(),
                    name: "read".into(),
                    demands: BTreeMap::from([(
                        "mount".to_string(),
                        microbe_core::shape::Val::paths([path.to_string()]),
                    )]),
                };
                // Assert the outcome, not just that nothing broke: a call that moves no state
                // trips no invariant however wrongly it was answered.
                let eff = cfg.grant_of(r);
                let want = eff.holds_cap("fs")
                    && microbe_core::grant::permits(&cfg.decls, eff.restriction("fs"), &op).is_ok();
                match t::call(cfg, r, &op) {
                    Ok(()) => assert!(want, "run {r} read {path} its restriction does not permit"),
                    Err(e) => assert!(!want, "run {r} refused {e:?} on a read it may make"),
                }
            }
        }
        Act::Terminate { run } => {
            if let Some(r) = nth_run(cfg, *run) {
                t::terminate(cfg, r);
            }
        }
        Act::Tick(n) => t::tick(cfg, *n),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// Whatever sequence an incubator is driven through, and whatever each transition answered, every
    /// theorem holds of the configuration afterwards.
    #[test]
    fn every_theorem_survives_every_sequence(acts in prop::collection::vec(act(), 1..40)) {
        let mut cfg = world();
        let root_grant = Grant::new()
            .with_bare_cap(SPAWN)
            .with_bare_cap("chat")
            .with_bare_cap("fs")
            .with_bound(TOKENS, fin(100))
            .with_bound(MEMORY, fin(50))
            .with_bound(RUNS_SPAWNED, fin(6))
            .with_bound(LIVE_RUNS, fin(4))
            .with_bound(ELAPSED, fin(60));
        // `fuel` is deliberately left unbounded at the root, so every run is UNMETERED on it and
        // G3's branch -- D8's normal case -- is reached instead of being dead in every sequence.
        // The operator bounds itself, so a root's meter opens OUT OF the operator's and every
        // theorem quantifies over a principal the walk could not otherwise reach.
        cfg.bound_operator(TOKENS, 400);
        cfg.bound_operator(RUNS_SPAWNED, 20);
        cfg.bound_operator(LIVE_RUNS, 8);
        // The operator's POINT, which is T7's base case: without it `operator_point` is `None` for
        // the whole walk and the branch where a silent root inherits it is never entered.
        cfg.bound_operator(ELAPSED, 500);
        root(&mut cfg, "root", root_grant);
        theorem::all(&cfg).map_err(|e| TestCaseError::fail(format!("at setup: {e}")))?;

        for (i, a) in acts.iter().enumerate() {
            let before = balances(&cfg);
            let acted = actor(&cfg, a);
            apply(&mut cfg, a);
            theorem::all(&cfg).map_err(|e| TestCaseError::fail(format!("after step {i} ({a:?}): {e}")))?;
            only_a_drawer_lowers_a_meter(&cfg, &before, &balances(&cfg), acted)
                .map_err(|e| TestCaseError::fail(format!("after step {i} ({a:?}): {e}")))?;
        }
    }

    /// Terminating a root leaves nothing of ITS subtree behind: no run, no call, no hold.
    ///
    /// Scoped to the subtree rather than to the whole configuration because the walk can admit a
    /// second root, which is another tree and no business of this one's end.
    #[test]
    fn the_root_takes_everything_with_it(acts in prop::collection::vec(act(), 1..25)) {
        let mut cfg = world();
        cfg.bound_operator(TOKENS, 400);
        cfg.bound_operator(RUNS_SPAWNED, 20);
        cfg.bound_operator(LIVE_RUNS, 8);
        cfg.bound_operator(ELAPSED, 500);
        // `fs` is what every Act::Spawn asks for: without it this root is denied every delegation
        // and the subtree this property terminates is never larger than one.
        let r = root(&mut cfg, "root", Grant::new()
            .with_bare_cap(SPAWN).with_bare_cap("chat").with_bare_cap("fs")
            .with_bound(TOKENS, fin(100)).with_bound(MEMORY, fin(50))
            .with_bound(RUNS_SPAWNED, fin(6)).with_bound(LIVE_RUNS, fin(4)));
        for a in &acts {
            apply(&mut cfg, a);
        }
        if cfg.runs.contains_key(&r) {
            let doomed: Vec<RunId> =
                cfg.runs.keys().copied().filter(|&x| cfg.path(x).contains(&r)).collect();
            t::terminate(&mut cfg, r);
            for d in &doomed {
                prop_assert!(!cfg.runs.contains_key(d), "run {d} outlived its root {r}");
            }
        }
        theorem::all(&cfg).map_err(TestCaseError::fail)?;
    }
}
