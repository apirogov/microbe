//! Section 7's transitions, case by case.
//!
//! Several of these name a defect the prose actually carried at some point. They are kept as
//! cases rather than as comments because a defect that was once reachable is the one most likely
//! to come back, and because each fails loudly if the rule it stands for is deleted.

mod common;

use common::*;
use microbe_core::config::{Config, OPERATOR};
use microbe_core::grant::{Grant, Operation};
use microbe_core::quantity::{ELAPSED, FUEL, Kind, LIVE_RUNS, MEMORY, RUNS_SPAWNED, SPAWN};
use microbe_core::shape::{Amount, Val};
use microbe_core::theorem;
use microbe_core::token::{Reason, Token};
use microbe_core::transition::{self as t, Violation};
use std::collections::{BTreeMap, BTreeSet};

fn op(cap: &str, name: &str) -> Operation {
    Operation { cap: cap.into(), name: name.into(), demands: BTreeMap::new() }
}

fn read(p: &str) -> Operation {
    Operation {
        cap: "fs".into(),
        name: "read".into(),
        demands: BTreeMap::from([("mount".to_string(), Val::paths([p.to_string()]))]),
    }
}

// --- admission ---------------------------------------------------------------------------------

/// The same parent can still spawn a child that reserves nothing, and then has nothing left.
#[test]
fn the_cost_alone_fits_where_cost_plus_reservation_does_not() {
    let mut cfg = world();
    let r = root(
        &mut cfg,
        "parent",
        Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(1)),
    );
    let c = t::open(&mut cfg, r, "child", &spore("child"), &Grant::new()).expect("one spawn fits");
    assert_eq!(meters(&cfg, r, RUNS_SPAWNED).1, 0, "balance spent by the spawn itself");
    theorem::all(&cfg).unwrap();

    // and a second is refused, by the cost check this time
    assert_eq!(
        t::open(&mut cfg, r, "g", &spore("g"), &Grant::new()).unwrap_err().token,
        Token::Exhausted
    );
    assert!(cfg.runs.contains_key(&c));
    theorem::all(&cfg).unwrap();
}

/// **Authority is decided before quantity.** A request that is both over-broad and unaffordable
/// is `denied`, because a retry would never be permitted and `exhausted` would invite one.
#[test]
fn authority_beats_quantity() {
    let mut cfg = world();
    // The parent holds neither `fs` nor any spawn balance.
    let r = root(
        &mut cfg,
        "parent",
        Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(0)),
    );
    let asked = Grant::new().with_cap("fs", mount("/"));
    assert_eq!(
        t::open(&mut cfg, r, "child", &spore("child"), &asked).unwrap_err().token,
        Token::Denied
    );
}

/// A bound wider than the *binding* bound is `denied` though it is not wider than the parent's
/// own grant, which is silent on the quantity and so holds top for it.
#[test]
fn a_silent_parent_still_cannot_widen_a_bound() {
    let mut cfg = world();
    let outer = root(
        &mut cfg,
        "outer",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    // `middle` says nothing about tokens, so its own grant holds top for them.
    let middle = t::open(
        &mut cfg,
        outer,
        "middle",
        &spore("middle"),
        &Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat"),
    )
    .expect("middle is admitted");
    assert_eq!(cfg.grant_of(middle).states(TOKENS), None, "silent");

    let asked = Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(1000));
    assert_eq!(
        t::open(&mut cfg, middle, "child", &spore("child"), &asked).unwrap_err().token,
        Token::Denied
    );

    let ok = Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(50));
    assert!(
        t::open(&mut cfg, middle, "child", &spore("child"), &ok).is_ok(),
        "within the outer cap"
    );
    theorem::all(&cfg).unwrap();
}

/// R7: a `requires` name absent is `precondition-failed`, and it is a verdict about the two
/// arguments rather than about the parent's authority -- the parent here holds `fs` perfectly
/// well and simply did not pass it on.
#[test]
fn an_unmet_requirement_is_precondition_failed_not_denied() {
    let mut cfg = world();
    let r =
        root(&mut cfg, "parent", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/data")));
    let needs_fs = spore_needing_fs("child");
    assert_eq!(
        t::open(&mut cfg, r, "needs_fs", &needs_fs, &Grant::new()).unwrap_err().token,
        Token::PreconditionFailed
    );

    let handed = Grant::new().with_cap("fs", mount("/data/x"));
    assert!(t::open(&mut cfg, r, "needs_fs", &needs_fs, &handed).is_ok());
}

/// Spawn is in every installed set, so a configuration without it cannot be built.
#[test]
#[should_panic(expected = "no run could delegate")]
fn a_configuration_without_spawn_is_not_an_incubator() {
    let mut d = decls();
    d.caps.remove(SPAWN);
    let _ = microbe_core::config::Config::new(d);
}

/// At a root only two rows can fire: the operator's grant is the top relative to the installed
/// set and holds no meter, so nothing can be wider than it and nothing can be short.
#[test]
fn a_root_admission_can_only_be_denied_or_precondition_failed() {
    let mut cfg = world();
    // Nothing is short: the operator holds no meter, so a huge bound is admitted.
    let big = Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(u64::MAX));
    assert!(t::admit(&mut cfg, OPERATOR, &spore("a"), &big).is_ok());
    // A name with nothing installed is outside the operator's top, so it is denied -- never
    // unavailable. The spore must declare it, or R7's drop would remove it before any check.
    let declares_it = microbe_core::spore::Spore::named("b").optionally("nope");
    let unknown = Grant::new().with_bare_cap("nope");
    assert_eq!(
        t::admit(&mut cfg, OPERATOR, &declares_it, &unknown).unwrap_err().token,
        Token::Denied
    );
    // And an unsatisfied declaration is precondition-failed.
    let needs = spore_needing_fs("c");
    assert_eq!(
        t::admit(&mut cfg, OPERATOR, &needs, &Grant::new()).unwrap_err().token,
        Token::PreconditionFailed
    );
}

/// A run that does not hold spawn cannot reach admission at all.
#[test]
fn without_the_spawn_capability_there_is_no_delegation() {
    let mut cfg = world();
    let r = root(&mut cfg, "parent", Grant::new().with_bare_cap("chat"));
    assert_eq!(
        t::open(&mut cfg, r, "child", &spore("child"), &Grant::new()).unwrap_err().token,
        Token::Denied
    );
}

// --- calls, spending and pooling ----------------------------------------------------------------

/// A **silent** child draws on its binding bound alongside every other descendant doing the same,
/// and they compete. A **stated** one is held out and cannot be starved (section 7's drawers rule).
#[test]
fn silent_children_pool_and_a_stated_bound_does_not() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    let quiet = t::open(&mut cfg, p, "quiet", &spore("quiet"), &Grant::new().with_bare_cap("chat"))
        .unwrap();
    let stated = t::open(
        &mut cfg,
        p,
        "stated",
        &spore("stated"),
        &Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(40)),
    )
    .unwrap();

    assert!(cfg.meter(quiet, TOKENS).is_none(), "silent: no meter of its own");
    assert_eq!(cfg.applicable(quiet, TOKENS), Some(p), "it draws on the parent's");
    assert_eq!(meters(&cfg, stated, TOKENS), (40, 40, 0, 0));
    assert_eq!(meters(&cfg, p, TOKENS), (100, 60, 40, 0), "40 held out for the stated child");

    // The silent child can spend the pool dry without touching the stated child's 40.
    t::spend(&mut cfg, quiet, TOKENS, 60).unwrap();
    assert_eq!(meters(&cfg, p, TOKENS), (100, 0, 40, 60));
    assert_eq!(meters(&cfg, stated, TOKENS), (40, 40, 0, 0), "drawers: not starved by a sibling");
    assert_eq!(t::spend(&mut cfg, quiet, TOKENS, 1), Err(Violation::G2));
    theorem::all(&cfg).unwrap();
}

/// **G5.** One silent sibling cannot release another's holding: without it two of them can hold
/// more than the ceiling between them with every equation still balancing.
#[test]
fn a_run_cannot_release_what_another_holds() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(MEMORY, fin(10)));
    let a = t::open(&mut cfg, p, "a", &spore("a"), &Grant::new()).unwrap();
    let b = t::open(&mut cfg, p, "b", &spore("b"), &Grant::new()).unwrap();

    t::take(&mut cfg, a, MEMORY, 6).unwrap();
    assert_eq!(t::release(&mut cfg, b, MEMORY, 6), Err(Violation::G5), "b holds none of it");
    assert_eq!(meters(&cfg, p, MEMORY), (10, 4, 0, 6));
    t::release(&mut cfg, a, MEMORY, 6).unwrap();
    assert_eq!(meters(&cfg, p, MEMORY), (10, 10, 0, 0));
    theorem::all(&cfg).unwrap();
}

/// **G4** is what makes a ceiling bound a ceiling.
#[test]
fn a_ceiling_refuses_the_take_that_would_cross_it() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bound(MEMORY, fin(10)));
    t::take(&mut cfg, p, MEMORY, 10).unwrap();
    assert_eq!(t::take(&mut cfg, p, MEMORY, 1), Err(Violation::G4));
    theorem::all(&cfg).unwrap();
}

/// **G3.** Where a run is unmetered there is nothing to draw from and nothing to check: the spend
/// moves nothing and is **not refused**. D8 makes this the normal case.
#[test]
fn an_unmetered_run_spends_freely_and_is_not_refused() {
    let mut cfg = world();
    let r = root(&mut cfg, "r", Grant::new().with_bare_cap("chat"));
    assert!(cfg.applicable(r, FUEL).is_none());
    assert_eq!(t::spend(&mut cfg, r, FUEL, u64::MAX), Ok(()));
    theorem::all(&cfg).unwrap();
}

// --- termination ---------------------------------------------------------------------------------

/// **Deepest first.** A grandchild's consumption must reach its parent before that parent
/// settles into its own, or it is credited to a meter already gone.
#[test]
fn a_grandchilds_spending_is_credited_all_the_way_up() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    let c = t::open(
        &mut cfg,
        p,
        "c",
        &spore("c"),
        &Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(60)),
    )
    .unwrap();
    let g = t::open(
        &mut cfg,
        c,
        "g",
        &spore("g"),
        &Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(30)),
    )
    .unwrap();

    t::spend(&mut cfg, g, TOKENS, 20).unwrap();
    theorem::all(&cfg).unwrap();

    t::terminate(&mut cfg, c); // takes the grandchild with it
    assert!(!cfg.runs.contains_key(&c) && !cfg.runs.contains_key(&g));
    assert_eq!(meters(&cfg, p, TOKENS), (100, 80, 0, 20), "the 20 arrived; the rest came back");
    theorem::all(&cfg).unwrap();
}

/// A ceiling stops ratcheting because step 2 releases against **the meter the unit was taken
/// against**, which is the dying run's applicable meter for the quantity.
///
/// `p` states the bound, so `p` holds the first of its own two units (D49) and one is left for a
/// child at a time.
#[test]
fn live_runs_does_not_ratchet_as_children_come_and_go() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(2)));
    assert_eq!(meters(&cfg, p, LIVE_RUNS), (2, 1, 0, 1), "p occupies the first unit itself");
    for _ in 0..5 {
        let c = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new()).expect("one at a time fits");
        assert_eq!(meters(&cfg, p, LIVE_RUNS).1, 0, "the second unit taken while the child lives");
        t::terminate(&mut cfg, c);
        assert_eq!(meters(&cfg, p, LIVE_RUNS), (2, 1, 0, 1), "returned, and p still holds its own");
        theorem::all(&cfg).unwrap();
    }
}

/// A full `live runs` ceiling refuses the next spawn with `exhausted`, at admission -- the same
/// token `runs spawned` places, differing only in where the refusal falls.
#[test]
fn a_full_live_runs_ceiling_refuses_exhausted() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(2)));
    let _a = t::open(&mut cfg, p, "a", &spore("a"), &Grant::new()).unwrap();
    assert_eq!(
        t::open(&mut cfg, p, "b", &spore("b"), &Grant::new()).unwrap_err().token,
        Token::Exhausted
    );
    theorem::all(&cfg).unwrap();
}

/// **`live runs: 1` is a run that exists and cannot spawn** (D49), and **a stated zero is refused**
/// outright, since a run needs the slot it occupies. Both are what "at most k runs live here"
/// says once the run counting is the subtree's root.
#[test]
fn a_live_runs_bound_counts_the_run_that_states_it() {
    let mut cfg = world();
    let one =
        root(&mut cfg, "one", Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(1)));
    assert_eq!(meters(&cfg, one, LIVE_RUNS), (1, 0, 0, 1), "its own slot is the only one");
    assert_eq!(
        t::open(&mut cfg, one, "c", &spore("c"), &Grant::new()).unwrap_err().token,
        Token::Exhausted,
        "nothing left to put a child in"
    );

    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(4)));
    let z = Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(0));
    let e = t::open(&mut cfg, p, "z", &spore("z"), &z).unwrap_err();
    assert_eq!(
        (e.token, e.reason),
        (Token::PreconditionFailed, Reason::Quantity(LIVE_RUNS.into())),
        "no limit ran out: a run with no room for itself cannot exist"
    );
    theorem::all(&cfg).unwrap();
}

// --- deadlines --------------------------------------------------------------------------------

/// A duration resolves at admission against the run's start, and the points compose by the meet
/// like any other bound: a child may state an EARLIER one and never a later, and silence takes the
/// parent's (T7). Nothing about a deadline is a special inheritance rule.
#[test]
fn a_deadline_resolves_to_a_point_and_never_widens() {
    let mut cfg = world();
    t::tick(&mut cfg, 100);
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(ELAPSED, fin(10)));
    assert_eq!(cfg.runs[&p].deadline, Some(110));

    t::tick(&mut cfg, 8); // eight seconds in, two left
    let five = Grant::new().with_bound(ELAPSED, fin(5));
    assert_eq!(
        t::open(&mut cfg, p, "late", &spore("late"), &five).unwrap_err().token,
        Token::Denied,
        "resolves past 110"
    );

    let two = t::open(&mut cfg, p, "ok", &spore("ok"), &Grant::new().with_bound(ELAPSED, fin(2)))
        .unwrap();
    assert_eq!(cfg.runs[&two].deadline, Some(110));
    let quiet = t::open(&mut cfg, p, "quiet", &spore("quiet"), &Grant::new()).unwrap();
    assert_eq!(cfg.runs[&quiet].deadline, Some(110), "silence inherits the parent's point");

    // and the other direction, which is the whole of what the meet does here: a child that wants
    // less gets less, and the parent's point is not a floor.
    let brief =
        t::open(&mut cfg, p, "brief", &spore("brief"), &Grant::new().with_bound(ELAPSED, fin(1)))
            .unwrap();
    assert_eq!(cfg.runs[&brief].deadline, Some(109), "the lesser point wins, not the parent's");

    assert!(!cfg.past_deadline(p));
    t::tick(&mut cfg, 5);
    assert!(cfg.past_deadline(p), "section 11 owns what happens then");
    theorem::all(&cfg).unwrap();
}

/// Elapsed real time is not reservable: nothing is held out of the parent while its own clock
/// runs, so no meter exists for it.
#[test]
fn a_deadline_holds_nothing_out() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(ELAPSED, fin(10)));
    assert!(cfg.meter(p, ELAPSED).is_none());
    let c =
        t::open(&mut cfg, p, "c", &spore("c"), &Grant::new().with_bound(ELAPSED, fin(5))).unwrap();
    assert!(cfg.meter(c, ELAPSED).is_none() && cfg.meter(p, ELAPSED).is_none());
}

// --- confinement --------------------------------------------------------------------------------

/// T4: no run holds authority no ancestor held, and narrowing is fieldwise.
#[test]
fn a_child_cannot_widen_a_field_its_parent_narrowed() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/data")));
    let wider = Grant::new().with_cap("fs", mount("/"));
    assert_eq!(t::open(&mut cfg, p, "c", &spore("c"), &wider).unwrap_err().token, Token::Denied);

    let narrower = Grant::new().with_cap("fs", mount("/data/x"));
    let c = t::open(&mut cfg, p, "c", &spore("c"), &narrower).unwrap();
    assert!(t::call(&mut cfg, c, &read("/data/x/f")).is_ok());
    assert_eq!(t::call(&mut cfg, c, &read("/data/other")).unwrap_err().token, Token::Denied);
    theorem::all(&cfg).unwrap();
}

/// **A granted name the manifest never declared is refused, not taken quietly** (D18). The
/// parent handed over what the code cannot request, which is its mistake to hear about; taking it
/// quietly left the parent never learning the name did nothing.
#[test]
fn a_name_the_manifest_never_declared_is_refused() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat"));
    let narrow_spore = microbe_core::spore::Spore::named("c").optionally("chat");
    let handed = Grant::new().with_bare_cap("chat").with_bare_cap("fs"); // fs undeclared
    let e = t::open(&mut cfg, p, "narrow_spore", &narrow_spore, &handed).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::PreconditionFailed, Reason::Capability("fs".into())));

    // And what the manifest does declare still passes, so the check is the name and not the grant.
    let ok = Grant::new().with_bare_cap("chat");
    let c =
        t::open(&mut cfg, p, "narrow_spore", &narrow_spore, &ok).expect("declared, so admitted");
    assert!(cfg.runs[&c].grant.holds_cap("chat"));
}

/// **An installed capability a run was not granted is `denied`**, which is the ordinary case: the
/// name exists and something answers it, and this run simply does not hold it. An *uninstalled*
/// name is a different case and is `a_root_cannot_be_granted_an_uninstalled_capability`.
#[test]
fn an_installed_capability_a_run_does_not_hold_is_denied() {
    let mut cfg = world();
    assert!(cfg.installed().contains("chat"), "installed -- the point is that it is not granted");
    let r = root(&mut cfg, "r", Grant::new());
    assert_eq!(t::call(&mut cfg, r, &op("chat", "complete")).unwrap_err().token, Token::Denied);
}

/// An explicit `unbounded` normalizes to silence in a delegated grant and takes no reservation.
#[test]
fn an_explicit_unbounded_takes_no_reservation() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    let g = Grant::new().with_bare_cap("chat").with_bound(TOKENS, Amount::Unbounded);
    let c = t::open(&mut cfg, p, "c", &spore("c"), &g).expect("no wider than the binding bound");
    assert!(cfg.meter(c, TOKENS).is_none(), "no meter, so nothing held out");
    assert_eq!(meters(&cfg, p, TOKENS), (100, 100, 0, 0));
    theorem::all(&cfg).unwrap();
}

// --- the operator edge ---------------------------------------------------------------------

/// **A root cannot be granted a capability nothing installs**, which is T8 and T4's operator edge
/// at once: the operator's capability half is the top relative to the installed set, so a name
/// outside that set is outside its grant and `denied`.
///
/// The walk reaches this too, through its rogue root act; this case names the token, which the walk
/// does not read. Both were needed: with neither, letting a root name anything passed the whole
/// suite.
#[test]
fn a_root_cannot_be_granted_an_uninstalled_capability() {
    let mut cfg = world();
    let e = t::admit(
        &mut cfg,
        OPERATOR,
        &spore_naming_rogue("r"),
        &Grant::new().with_bare_cap(SPAWN).with_bare_cap(ROGUE),
    )
    .unwrap_err();
    assert_eq!(
        (e.token, e.reason),
        (Token::Denied, Reason::Capability(ROGUE.into())),
        "outside the operator's top, so outside what it can hand on"
    );
    assert!(cfg.runs.is_empty(), "and the refusal moved nothing");
    theorem::all(&cfg).unwrap();
}

// --- D27: a limit that is not enforced is not a limit ------------------------------------------

/// **The operator bounds itself like any parent**, and a chain is bounded by the bound it states
/// rather than by a second kind of limit no grant can name. Without one, nothing above a root is
/// bounded -- D8's normal case -- and the tree grows without end.
#[test]
fn an_operator_bound_bounds_an_otherwise_unmetered_tree() {
    let mut cfg = world();
    let mut who = root(&mut cfg, "r", Grant::new().with_bare_cap(SPAWN));
    assert!(cfg.applicable(who, RUNS_SPAWNED).is_none(), "nothing meters this tree");
    t::terminate(&mut cfg, who);

    cfg.bound_operator(RUNS_SPAWNED, 3);
    who = root(&mut cfg, "r", Grant::new().with_bare_cap(SPAWN));
    for _ in 0..2 {
        who = t::open(&mut cfg, who, "c", &spore("c"), &Grant::new().with_bare_cap(SPAWN))
            .expect("within what the operator allowed itself");
    }
    assert_eq!(
        t::open(&mut cfg, who, "c", &spore("c"), &Grant::new()).unwrap_err().token,
        Token::Exhausted,
        "the operator's own meter is empty, and it is an ordinary meter"
    );
    theorem::all(&cfg).unwrap();
}

/// A cap across everything the operator admits is a `live runs` bound it holds itself to, which
/// every root run draws on -- siblings compete for it exactly as they would under any parent.
#[test]
fn an_operator_live_runs_bound_spans_every_root() {
    let mut cfg = world();
    cfg.bound_operator(LIVE_RUNS, 2);
    let a = root(&mut cfg, "a", Grant::new().with_bare_cap(SPAWN));
    let _b = root(&mut cfg, "b", Grant::new().with_bare_cap(SPAWN));
    assert_eq!(
        t::admit(&mut cfg, OPERATOR, &spore("c"), &Grant::new()).unwrap_err().token,
        Token::Exhausted,
        "two roots fill the operator's own ceiling"
    );

    t::terminate(&mut cfg, a);
    assert!(t::admit(&mut cfg, OPERATOR, &spore("c"), &Grant::new()).is_ok(), "room again");
    theorem::all(&cfg).unwrap();
}

// --- D18: handing over what the spore never asked for is refused -------------------------------

/// **The refusal precedes every move.** A grant naming a capability the manifest never declared
/// is refused with that name as the reason, and nothing has been held out of the parent by the
/// time it is -- which is what a quiet drop cost: a meter for a quantity the run can never move,
/// and a delegation hold out of the parent in favour of nothing.
#[test]
fn a_capability_the_manifest_never_declared_refuses_before_anything_moves() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    // The child's manifest declares neither `chat` nor spawn, so handing `chat` over is the
    // parent's mistake -- and `chat.tokens` rides along on a name that was never asked for.
    let narrow = microbe_core::spore::Spore::named("c").optionally("fs");
    let handed = Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(40));
    let e = t::open(&mut cfg, p, "narrow", &narrow, &handed).unwrap_err();

    assert_eq!((e.token, e.reason), (Token::PreconditionFailed, Reason::Capability("chat".into())));
    assert_eq!(meters(&cfg, p, TOKENS), (100, 100, 0, 0), "nothing was held out of the parent");
    assert_eq!(live(&cfg), vec![p], "and no child exists");
    theorem::all(&cfg).unwrap();
}

/// **The three core quantities are unqualified**, belonging to no capability (section 6), so no
/// manifest declares them and nothing a manifest omits reaches them: a spore that declares nothing
/// at all is still granted `memory`.
#[test]
fn a_core_quantity_needs_no_declaration() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(MEMORY, fin(50)));
    let narrow = microbe_core::spore::Spore::named("c"); // declares nothing at all
    let handed = Grant::new().with_bound(MEMORY, fin(20));
    let c = t::open(&mut cfg, p, "narrow", &narrow, &handed).unwrap();

    assert_eq!(cfg.runs[&c].grant.states(MEMORY), Some(Amount::Finite(20)), "`memory` stayed");
    assert_eq!(meters(&cfg, c, MEMORY), (20, 20, 0, 0));
    theorem::all(&cfg).unwrap();
}

/// **A bound whose capability the grant never names is refused.** The other shape of the same
/// mistake: naming a dimension of a capability you are not handing over. Both are reported rather
/// than quietly undone, which is what made the two one rule (D18).
#[test]
fn a_bound_whose_capability_is_never_granted_is_refused() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(5)));
    // The spore declares spawn as optional, so the name itself is unobjectionable.
    let declares_spawn = microbe_core::spore::Spore::named("c").optionally(SPAWN);
    let handed = Grant::new().with_bound(RUNS_SPAWNED, fin(3)); // the bound, not the capability
    let c = t::open(&mut cfg, p, "declares_spawn", &declares_spawn, &handed);

    assert_eq!(
        c.unwrap_err().token,
        Token::PreconditionFailed,
        "the useless bound is reported, not undone"
    );
    assert_eq!(
        meters(&cfg, p, RUNS_SPAWNED).1,
        5,
        "and nothing moved: the checks precede the moves"
    );

    // Naming the capability too, the same bound is ordinary.
    let ok = Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(3));
    assert!(t::open(&mut cfg, p, "declares_spawn", &declares_spawn, &ok).is_ok());
    theorem::all(&cfg).unwrap();
}

/// **`unbounded` is not a bound, so there is nothing to refuse** (D8, D18).
///
/// A bound written at `unbounded` is the same grant as no bound at all, and normalization deletes
/// it -- so naming an ungranted capability's quantity that way is admitted, while naming it with a
/// finite bound is refused. Checking before normalizing made the answer depend on how the grant was
/// spelled, which section 4's canonical form forbids.
#[test]
fn an_unbounded_bound_on_an_ungranted_capability_is_not_a_bound() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    let s = microbe_core::spore::Spore::named("c").optionally("chat");

    // `chat` is not granted, and `chat.tokens` is stated at the top: the same grant as silence.
    let silent = Grant::new().with_bound(TOKENS, Amount::Unbounded);
    assert!(
        t::open(&mut cfg, p, "s", &s, &silent).is_ok(),
        "unbounded says nothing, so nothing is wrong"
    );

    // The same shape with a finite bound is the mistake D18 exists to report.
    let useless = Grant::new().with_bound(TOKENS, fin(10));
    assert_eq!(
        t::open(&mut cfg, p, "s", &s, &useless).unwrap_err().reason,
        Reason::Quantity(TOKENS.into()),
        "a finite bound on a capability the grant does not name is refused"
    );
    theorem::all(&cfg).unwrap();
}

// --- D30/D31: the spawn capability's three operations, and what a handle is ---------------------

/// **G10.** A handle may be used only by the run that spawned the target. A run holding a handle
/// cannot pass it on, so a sub-microbe is reached by its parent and by nobody else.
#[test]
fn a_handle_serves_only_the_run_that_spawned_it() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));
    let a = t::open(&mut cfg, p, "a", &spore("a"), &Grant::new().with_bare_cap(SPAWN)).unwrap();
    let b = t::open(&mut cfg, p, "b", &spore("b"), &Grant::new().with_bare_cap(SPAWN)).unwrap();

    // `a` learns `b`'s handle somehow -- a forged integer, or one passed to it. Neither works.
    assert_eq!(t::call_run(&mut cfg, a, b, vec!["x".into()]).unwrap_err().token, Token::Denied);
    assert_eq!(t::close(&mut cfg, a, b).unwrap_err().token, Token::Denied);
    // and their parent can reach both
    assert!(t::call_run(&mut cfg, p, a, vec!["x".into()]).is_ok());
    assert!(t::call_run(&mut cfg, p, b, vec!["x".into()]).is_ok());
    theorem::all(&cfg).unwrap();
}

/// Forging a handle buys nothing, which is why the model needs no separate unforgeability: a
/// handle is a run's id, and the incubator answers it only to that run's parent.
#[test]
fn a_forged_handle_reaches_nothing() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));
    for guess in [0usize, 1, 2, 99] {
        assert_eq!(t::call_run(&mut cfg, p, guess, vec![]).unwrap_err().token, Token::Denied);
    }
}

/// `close` is the parent's own act (D30), and returns the `live runs` unit the child held.
#[test]
fn close_ends_a_run_and_returns_what_it_held() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(2)));
    let c = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new()).unwrap();
    assert_eq!(meters(&cfg, p, LIVE_RUNS).1, 0, "p holds one, the child the other");
    assert_eq!(
        t::open(&mut cfg, p, "d", &spore("d"), &Grant::new()).unwrap_err().token,
        Token::Exhausted,
        "so a second cannot open"
    );

    t::close(&mut cfg, p, c).unwrap();
    assert!(!cfg.runs.contains_key(&c));
    assert_eq!(meters(&cfg, p, LIVE_RUNS), (2, 1, 0, 1), "the child's unit back, p's still held");
    assert!(t::open(&mut cfg, p, "d", &spore("d"), &Grant::new()).is_ok());
    theorem::all(&cfg).unwrap();
}

/// One-shot is `open`, `call`, `close` fused -- D7's sugar, not a fourth mechanism. Arguments
/// arrive with the call that reaches the run (D30), and a result crosses back.
#[test]
fn one_shot_is_the_three_operations_fused() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(3)));

    let h = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new()).unwrap();
    let out = t::call_run(&mut cfg, p, h, vec!["again".into()]).unwrap();
    assert_eq!(out, vec!["again".to_string()], "a result crosses back");
    t::close(&mut cfg, p, h).unwrap();
    assert!(cfg.runs.is_empty() || !cfg.runs.contains_key(&h));

    // A session is the same three with more calls between, and costs one spawn either way.
    let s = t::open(&mut cfg, p, "s", &spore("s"), &Grant::new()).unwrap();
    for i in 0..5 {
        assert!(t::call_run(&mut cfg, p, s, vec![format!("{i}")]).is_ok());
    }
    assert_eq!(meters(&cfg, p, RUNS_SPAWNED).1, 1, "two opens, five calls, two spawns charged");
    theorem::all(&cfg).unwrap();
}

/// A sub-microbe cannot outlive its parent, whichever way the parent ends.
#[test]
fn a_child_cannot_outlive_its_parent() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));
    let c = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new().with_bare_cap(SPAWN)).unwrap();
    let g = t::open(&mut cfg, c, "g", &spore("g"), &Grant::new()).unwrap();

    t::close(&mut cfg, p, c).unwrap();
    assert!(!cfg.runs.contains_key(&c) && !cfg.runs.contains_key(&g), "the whole subtree went");
    theorem::all(&cfg).unwrap();
}

/// Without the spawn capability none of the three operations is reachable.
#[test]
fn the_three_operations_need_the_capability() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));
    let c = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new()).unwrap();
    assert_eq!(
        t::call_run(&mut cfg, c, p, vec![]).unwrap_err().token,
        Token::Denied,
        "c holds no spawn"
    );
    assert_eq!(t::close(&mut cfg, c, p).unwrap_err().token, Token::Denied);
}

/// A grant whose field carries a value of the wrong shape is refused at admission: it is not a
/// narrower grant or a wider one, so no comparison answers it and nothing downstream should meet
/// it. The type cannot rule it out, which is why admission does.
#[test]
fn a_malformed_grant_is_refused_at_admission() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/")));
    let bad = Grant::new()
        .with_cap("fs", BTreeMap::from([("mount".to_string(), Val::Amount(Amount::Finite(3)))]));
    assert_eq!(
        t::open(&mut cfg, p, "c", &spore("c"), &bad).unwrap_err().token,
        Token::PreconditionFailed
    );
    theorem::all(&cfg).unwrap();
}

/// **A minimum binds where the capability is granted, required or optional alike.**
///
/// A floor on an optional capability is a real thing to say: *if you give me a cache at all, give
/// me at least this much, because a smaller one is worse than none.* Granting it below that floor
/// is refused rather than quietly dropped -- a parent that hands a capability over and has it
/// silently go unused is the surprise this avoids.
#[test]
fn an_optional_capability_granted_below_its_floor_is_refused() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/")));
    let wants_data = microbe_core::spore::Spore::named("c").optionally_at_least(
        "fs",
        "mount",
        Val::paths(["/data".to_string()]),
    );

    // not granted at all: absent, which is what optional means
    assert!(t::open(&mut cfg, p, "wants_data", &wants_data, &Grant::new()).is_ok());

    // granted below the floor: refused, not silently dropped
    let too_narrow = Grant::new().with_cap("fs", mount("/data/x"));
    assert_eq!(
        t::open(&mut cfg, p, "wants_data", &wants_data, &too_narrow).unwrap_err().token,
        Token::PreconditionFailed,
        "a floor the parent cannot meet is said, not swallowed"
    );

    // granted at or above it: ordinary
    assert!(
        t::open(
            &mut cfg,
            p,
            "wants_data",
            &wants_data,
            &Grant::new().with_cap("fs", mount("/data"))
        )
        .is_ok()
    );
    theorem::all(&cfg).unwrap();
}

// --- the reason a refusal carries ----------------------------------------------------------

/// **A reason names which part of what the asker already knew went wrong.** It is a payload, not a
/// token: a caller that ignores it behaves exactly as before, while one that reads it gets the
/// four different next acts that would otherwise have cost four tokens.
#[test]
fn a_refusal_names_what_it_refused() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new()
            .with_bare_cap(SPAWN)
            .with_bare_cap("chat")
            .with_cap("fs", mount("/data"))
            .with_bound(TOKENS, fin(0))
            .with_bound(RUNS_SPAWNED, fin(4)),
    );

    // a capability the asker does not hold
    let e = t::call(&mut cfg, p, &op("nope", "x")).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::Denied, Reason::Capability("nope".into())));

    // a field narrower than the demand
    let e = t::call(&mut cfg, p, &read("/other")).unwrap_err();
    assert_eq!(e.token, Token::Denied);
    assert_eq!(e.reason, Reason::Field("fs".into(), "mount".into()));

    // WHICH quantity ran out -- the whole point: retry with more of that one, not of some other.
    // A call reserves nothing (D53), so `exhausted` reaches the spend rather than the call.
    assert_eq!(t::spend(&mut cfg, p, TOKENS, 1), Err(Violation::G2));

    // a handle for a run the asker did not spawn
    let e = t::call_run(&mut cfg, p, 999, vec![]).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::Denied, Reason::Handle));

    // a `requires` name the grant does not carry
    let e = t::open(&mut cfg, p, "c", &spore_needing_fs("c"), &Grant::new()).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::PreconditionFailed, Reason::Capability("fs".into())));

    // a bound naming a capability the request never names
    let stray = Grant::new().with_bound(TOKENS, fin(1));
    let e = t::open(&mut cfg, p, "c", &spore("c"), &stray).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::PreconditionFailed, Reason::Quantity(TOKENS.into())));

    theorem::all(&cfg).unwrap();
}

/// Two `exhausted` refusals that a caller must act on differently, told apart only by the reason.
#[test]
fn exhausted_says_which_limit() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new()
            .with_bare_cap(SPAWN)
            .with_bound(RUNS_SPAWNED, fin(1))
            .with_bound(LIVE_RUNS, fin(9)),
    );
    let _c = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new()).unwrap();
    let e = t::open(&mut cfg, p, "d", &spore("d"), &Grant::new()).unwrap_err();
    assert_eq!(e.reason, Reason::Quantity(RUNS_SPAWNED.into()), "not `live runs`, which has room");

    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new()
            .with_bare_cap(SPAWN)
            .with_bound(RUNS_SPAWNED, fin(9))
            .with_bound(LIVE_RUNS, fin(2)),
    );
    let _c = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new()).unwrap();
    let e = t::open(&mut cfg, p, "d", &spore("d"), &Grant::new()).unwrap_err();
    assert_eq!(e.reason, Reason::Quantity(LIVE_RUNS.into()), "and here the other way round");
}

/// **A reason names the field that actually failed**, not whichever sorts first. With one narrowing
/// field the two are the same answer, which is how a finder that never isolated a field passed.
#[test]
fn a_denied_reason_names_the_offending_field() {
    let mut cfg = world();
    let r = root(&mut cfg, "r", Grant::new().with_cap("fs", mount("/data")));

    // `mode` is at top and satisfied; `mount` is the violation -- and `mode` sorts first.
    let op = Operation {
        cap: "fs".into(),
        name: "read".into(),
        demands: BTreeMap::from([
            ("mode".to_string(), Val::Names(BTreeSet::from(["read".to_string()]))),
            ("mount".to_string(), Val::paths(["/elsewhere".to_string()])),
        ]),
    };
    let e = t::call(&mut cfg, r, &op).unwrap_err();
    assert_eq!(e.token, Token::Denied);
    assert_eq!(e.reason, Reason::Field("fs".into(), "mount".into()), "not `mode`, which was fine");
}

/// **And the capability that actually failed.** A capability legitimately narrowed must not be
/// named in place of one the parent does not hold at all -- which a finder testing each capability
/// *unrestricted* gets backwards, since a narrowed one fails that harder test.
#[test]
fn a_denied_reason_names_the_offending_capability() {
    let mut cfg = world();
    // the parent holds fs narrowed, and does NOT hold spawn-granting rights over `chat`
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/data")));

    // fs is narrowed further -- legitimate. `nope` is not held by the parent at all -- the real
    // violation. It sorts AFTER "fs", so a finder that returns the first key names the wrong one:
    let asked = Grant::new().with_cap("fs", mount("/data/x")).with_bare_cap("nope");
    let declares = microbe_core::spore::Spore::named("c").optionally("fs").optionally("nope");
    let e = t::open(&mut cfg, p, "declares", &declares, &asked).unwrap_err();
    assert_eq!(e.token, Token::Denied);
    assert_eq!(
        e.reason,
        Reason::Capability("nope".into()),
        "not `fs`, which was legitimately narrowed"
    );
}

/// **A capability cannot declare a deadline dimension** (section 6): the deadline kind belongs to
/// elapsed real time, of which a run has one.
///
/// Nothing checked this. A capability declaring `Kind::Deadline` installed and admitted cleanly.
#[test]
#[should_panic(expected = "deadline")]
fn a_capability_declaring_a_deadline_dimension_is_not_an_incubator() {
    let mut d = decls();
    d.caps.get_mut("chat").unwrap().spends.insert("chat.patience".into(), Kind::Deadline);
    let _ = Config::new(d);
}

/// **A capability cannot declare a core quantity** (D23): the three belong to no capability, and
/// one shadowed would make `declarer` name a capability for `fuel` -- after which D18's
/// drop-with-the-capability rule would try to drop a quantity nothing may drop.
#[test]
#[should_panic(expected = "core quantity")]
fn a_capability_shadowing_a_core_quantity_is_not_an_incubator() {
    let mut d = decls();
    d.caps.get_mut("chat").unwrap().spends.insert(FUEL.into(), Kind::Budget);
    let _ = Config::new(d);
}

/// **The operator states a point, and it reaches the whole tree** (section 7, D27). Not by a rule
/// of its own: the points meet like any other bound, so a root may state an earlier one and never
/// a later, and a grandchild is held to the least of all three.

#[test]
fn an_operator_point_reaches_every_depth() {
    let mut cfg = world();
    t::tick(&mut cfg, 100);
    cfg.bound_operator(ELAPSED, 150);

    let late = Grant::new().with_bare_cap(SPAWN).with_bound(ELAPSED, fin(80));
    let e = t::admit(&mut cfg, OPERATOR, &spore("late"), &late).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::Denied, Reason::Quantity(ELAPSED.into())));

    let r = root(&mut cfg, "r", Grant::new().with_bare_cap(SPAWN).with_bound(ELAPSED, fin(30)));
    assert_eq!(cfg.runs[&r].deadline, Some(130), "its own, earlier than the operator's");

    let kid = t::open(&mut cfg, r, "kid", &spore("kid"), &Grant::new()).unwrap();
    assert_eq!(cfg.runs[&kid].deadline, Some(130), "silence takes the parent's");
    let brief =
        t::open(&mut cfg, r, "brief", &spore("brief"), &Grant::new().with_bound(ELAPSED, fin(5)))
            .unwrap();
    assert_eq!(cfg.runs[&brief].deadline, Some(105), "and a child may still go earlier");
    theorem::all(&cfg).unwrap();
}

/// **A root that states no point still takes the operator's** (T7, D8). The silent grant is the
/// normal case, so an operator point that only bound roots which restated it would bound almost
/// nothing. The operator is no key of `runs`, so a root's inherited point comes from
/// `operator_point` and not from the runs map.
#[test]
fn a_silent_root_takes_the_operator_point() {
    let mut cfg = world();
    t::tick(&mut cfg, 100);
    cfg.bound_operator(ELAPSED, 150);

    let r = root(&mut cfg, "r", Grant::new().with_bare_cap(SPAWN));
    assert_eq!(cfg.runs[&r].deadline, Some(150), "silence takes the operator's point");

    let kid = t::open(&mut cfg, r, "kid", &spore("kid"), &Grant::new()).unwrap();
    assert_eq!(cfg.runs[&kid].deadline, Some(150), "and it reaches the subtree below it");
    theorem::all(&cfg).unwrap();
}

/// **A caller learns nothing about a capability it does not hold** (D26).
///
/// The name is checked before `permits`, which reads the called capability's declared fields. Were
/// it the other way round, a call demanding a field would be refused naming that field -- telling a
/// caller which fields a capability it does not hold declares.
#[test]
fn a_run_cannot_probe_a_capability_it_does_not_hold() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));

    // `mount` IS a field `fs` declares; `nosuch` is not. Both must answer the same way, or the
    // difference between them is the probe.
    for f in ["mount", "nosuch"] {
        let op = Operation {
            cap: "fs".into(),
            name: "read".into(),
            demands: BTreeMap::from([(f.to_string(), Val::paths(["/data".to_string()]))]),
        };
        let e = t::call(&mut cfg, p, &op).unwrap_err();
        assert_eq!(
            (e.token, e.reason),
            (Token::Denied, Reason::Capability("fs".into())),
            "{f}: the name it does not hold, never the field"
        );
    }
    theorem::all(&cfg).unwrap();
}

/// **A handle refusal is an authority refusal, and costs nothing** (G10 at step 4, D50).
///
/// It comes *after* the capability check, so a run that does not hold spawn learns nothing about
/// the handle it passed -- it hears only that it lacks spawn. That half is load-bearing and this
/// case binds it.
///
/// **What this case does NOT establish** is G10's position relative to the hold. Moving it back
/// after the dispatch fails nothing here, because a spawn call carries no figures, so no hold is
/// taken and settle returns nothing either way. The order matters to the model's claim that a
/// guard refusal moves nothing (D50), and would bite if spawn ever carried a figure; today no case
/// can tell the two apart.
#[test]
fn a_handle_refusal_is_authority_and_moves_nothing() {
    let mut cfg = world();
    let a = root(&mut cfg, "a", Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(4)));
    let b = root(&mut cfg, "b", Grant::new().with_bare_cap(SPAWN).with_bound(RUNS_SPAWNED, fin(4)));
    let mine = t::open(&mut cfg, a, "c", &spore("c"), &Grant::new()).unwrap();

    let before = meters(&cfg, b, RUNS_SPAWNED);
    let e = t::close(&mut cfg, b, mine).unwrap_err();
    assert_eq!((e.token, e.reason), (Token::Denied, Reason::Handle), "not b's to close");
    assert_eq!(meters(&cfg, b, RUNS_SPAWNED), before, "and it cost b nothing");
    assert!(cfg.runs.contains_key(&mine), "and the target is untouched");

    // A run without spawn hears about spawn, never about the handle.
    let n = root(&mut cfg, "n", Grant::new());
    let e = t::close(&mut cfg, n, mine).unwrap_err();
    assert_eq!(e.reason, Reason::Capability(SPAWN.into()), "the name it lacks, not the handle");
    theorem::all(&cfg).unwrap();
}

/// **A child cannot be granted its parent's whole ceiling** (D52), and the refusal is `denied`.
///
/// The parent occupies one unit of its own bound (D49), so its balance can never reach that bound
/// while it lives and no waiting makes the request satisfiable -- which is what section 5 keeps
/// `denied` for. One less is permitted, so the rule narrows by exactly the parent's own slot.
#[test]
fn a_child_cannot_hold_its_parents_whole_ceiling() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(4)));

    let whole = Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(4));
    let e = t::open(&mut cfg, p, "c", &spore("c"), &whole).unwrap_err();
    assert_eq!(
        (e.token, e.reason),
        (Token::Denied, Reason::Quantity(LIVE_RUNS.into())),
        "never satisfiable, so not `exhausted`"
    );

    let one_less = Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(3));
    let c = t::open(&mut cfg, p, "c", &spore("c"), &one_less)
        .expect("one less is the most it may hold");
    assert_eq!(
        meters(&cfg, p, LIVE_RUNS),
        (4, 0, 3, 1),
        "p's own slot, and the child's whole hold"
    );
    assert_eq!(meters(&cfg, c, LIVE_RUNS), (3, 2, 0, 1), "the child spends the first on itself");
    theorem::all(&cfg).unwrap();
}

/// **The subtraction is what the holder PERMANENTLY occupies, which is zero almost everywhere**
/// (D52). Two cases where a child may hold its parent's whole ceiling, because no slot is taken for
/// life:
///
/// - **`memory`**, which no run occupies by existing. A parent holding some of its own is a
///   *transient* matter, caught by the reservation check against the balance, not by this one.
/// - **the operator**, which is no run and holds no `live runs` slot, so a root may hold its whole
///   count.
///
/// A rule written as "strictly narrower for a ceiling" refused both, for a reason that applies to
/// neither.
#[test]
fn a_whole_ceiling_passes_where_nothing_permanently_occupies_it() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bound(MEMORY, fin(8)).with_bound(LIVE_RUNS, fin(4)),
    );
    let whole_memory = Grant::new().with_bound(MEMORY, fin(8));
    t::open(&mut cfg, p, "c", &spore("c"), &whole_memory)
        .expect("no run occupies memory by existing");

    let mut op = world();
    op.bound_operator(LIVE_RUNS, 4);
    let whole_count = Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(4));
    t::admit(&mut op, OPERATOR, &spore("r"), &whole_count)
        .expect("the operator is no run and holds no slot");

    theorem::all(&cfg).unwrap();
    theorem::all(&op).unwrap();
}

/// **`live runs` is the one ceiling a run may not move** (D51, D55). Its holding moves at `admit`
/// and `terminate` and nowhere else: a run that released the slot it occupies could then spawn its
/// whole allowance while still alive, and G5 would say nothing, since it holds exactly one.
///
/// Every other ceiling a capability declares IS the run's to move while answering a call, which
/// the session case below holds -- so this one is about `live runs`, not about capabilities.
#[test]
fn a_run_cannot_move_its_own_live_runs_slot() {
    let mut cfg = world();
    let g =
        Grant::new().with_bare_cap(SPAWN).with_bound(LIVE_RUNS, fin(3)).with_bound(MEMORY, fin(8));
    let p = root(&mut cfg, "p", g);
    assert_eq!(meters(&cfg, p, LIVE_RUNS).3, 1, "it holds its own slot");

    assert_eq!(
        t::release(&mut cfg, p, LIVE_RUNS, 1),
        Err(Violation::G13),
        "releasing its own slot would put it outside its own ceiling"
    );
    assert_eq!(t::take(&mut cfg, p, LIVE_RUNS, 1), Err(Violation::G13), "nor may it take more");
    assert_eq!(meters(&cfg, p, LIVE_RUNS), (3, 2, 0, 1), "and neither moved anything");

    // `memory` is ambient, so the same run moves it freely.
    assert_eq!(t::take(&mut cfg, p, MEMORY, 1), Ok(()));
    assert_eq!(t::release(&mut cfg, p, MEMORY, 1), Ok(()));
    theorem::all(&cfg).unwrap();
}

/// **A transition moves only its own kind**: `take` and `release` a ceiling, `spend` a budget.
///
/// The guard that asked what DECLARES a name could not tell `fuel` from `memory`, since nothing
/// declares either, so an ambient budget passed a ceiling's transition. The damage is not a looser
/// model: a spend against a ceiling adds to `in use` with no holding behind it, and T3 reads a
/// ceiling's `in use` as the sum of its holdings -- so each refusal below is a theorem standing up.
#[test]
fn a_transition_moves_only_its_own_kind() {
    let mut cfg = world();
    let g = Grant::new()
        .with_bare_cap("chat")
        .with_bound(MEMORY, fin(8))
        .with_bound(FUEL, fin(8))
        .with_bound(TOKENS, fin(8));
    let p = root(&mut cfg, "p", g);

    assert_eq!(t::take(&mut cfg, p, FUEL, 2), Err(Violation::G13), "a budget is not taken");
    assert_eq!(t::release(&mut cfg, p, FUEL, 2), Err(Violation::G13), "nor released");
    assert_eq!(t::spend(&mut cfg, p, MEMORY, 2), Err(Violation::G13), "a ceiling is not spent");
    assert_eq!(
        t::take(&mut cfg, p, "bogus", 1),
        Err(Violation::G13),
        "and a name the model does not know is not a ceiling either, though G3 would have made it \
         a no-op and hidden this"
    );

    assert_eq!(meters(&cfg, p, FUEL), (8, 8, 0, 0), "nothing moved on the refusals");
    assert_eq!(meters(&cfg, p, MEMORY), (8, 8, 0, 0));

    // each kind through its own transition, including both of `chat`'s own dimensions, which its
    // code moves while answering a call (D51, D55)
    assert_eq!(t::take(&mut cfg, p, MEMORY, 2), Ok(()));
    assert_eq!(t::spend(&mut cfg, p, FUEL, 2), Ok(()));
    assert_eq!(t::spend(&mut cfg, p, TOKENS, 2), Ok(()));
    theorem::all(&cfg).unwrap();
}

/// **A capability's own ceiling is taken and released by its code** (D55): the acquire-and-return
/// shape -- an open handle, a live connection, a session -- which no budget expresses, a budget
/// being consumed and never given back.
///
/// `live runs` is the one ceiling excepted, and the case above it holds that line.
#[test]
fn a_capability_takes_and_releases_its_own_ceiling() {
    let mut cfg = world();
    let g =
        Grant::new().with_bare_cap("chat").with_bound(MEMORY, fin(8)).with_bound(SESSIONS, fin(2));
    let p = root(&mut cfg, "p", g);

    assert_eq!(t::take(&mut cfg, p, SESSIONS, 1), Ok(()), "one session open");
    assert_eq!(t::take(&mut cfg, p, SESSIONS, 1), Ok(()), "and a second");
    assert_eq!(meters(&cfg, p, SESSIONS), (2, 0, 0, 2), "both held at once");
    assert_eq!(
        t::take(&mut cfg, p, SESSIONS, 1),
        Err(Violation::G4),
        "a third is refused by the ceiling, which is the whole point of declaring one"
    );

    assert_eq!(t::release(&mut cfg, p, SESSIONS, 2), Ok(()), "closing them returns the holdings");
    assert_eq!(meters(&cfg, p, SESSIONS), (2, 2, 0, 0), "and the ceiling is free again");
    assert_eq!(
        t::take(&mut cfg, p, SESSIONS, 2),
        Ok(()),
        "which a budget could never do, having been consumed"
    );
    theorem::all(&cfg).unwrap();
}

/// **A bound naming a capability the request does not name is refused** (D18), and the refusal
/// names the quantity.
#[test]
fn a_bound_without_its_capability_is_refused() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new().with_bare_cap(SPAWN).with_bare_cap("chat").with_bound(TOKENS, fin(100)),
    );
    let e = t::open(&mut cfg, p, "c", &spore("c"), &Grant::new().with_bound(TOKENS, fin(50)))
        .unwrap_err();
    assert_eq!((e.token, e.reason), (Token::PreconditionFailed, Reason::Quantity(TOKENS.into())));

    let with = Grant::new().with_bare_cap("chat").with_bound(TOKENS, fin(50));
    assert!(t::open(&mut cfg, p, "c", &spore("c"), &with).is_ok());
    theorem::all(&cfg).unwrap();
}

/// **A field floor binds where the capability is granted** (D36): a grant handing `fs` over more
/// narrowly than the spore says it needs is refused, naming the field.
///
/// A manifest declares no floor on a QUANTITY -- how much fuel or time a microbe needs is not
/// knowable for an arbitrary one -- so every floor here is a field's.
#[test]
fn a_granted_capability_narrower_than_its_field_floor_is_refused() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/")));
    let needs = microbe_core::spore::Spore::named("c").optionally_at_least(
        "fs",
        "mount",
        Val::Paths(["/data".into()].into()),
    );

    let narrow = Grant::new().with_cap("fs", mount("/data/x"));
    let e = t::open(&mut cfg, p, "needs", &needs, &narrow).unwrap_err();
    assert_eq!(
        (e.token, e.reason),
        (Token::PreconditionFailed, Reason::Field("fs".into(), "mount".into()))
    );

    assert!(
        t::open(&mut cfg, p, "needs", &needs, &Grant::new().with_cap("fs", mount("/data"))).is_ok()
    );
    theorem::all(&cfg).unwrap();
}

/// **A floor on a capability nobody granted is absent, not unmet** (D36): that is what `optional`
/// means, and the run is admitted without it.
#[test]
fn a_floor_on_an_ungranted_capability_does_not_bind() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN).with_cap("fs", mount("/")));
    let needs = microbe_core::spore::Spore::named("c").optionally_at_least(
        "fs",
        "mount",
        Val::Paths(["/data".into()].into()),
    );
    assert!(t::open(&mut cfg, p, "needs", &needs, &Grant::new()).is_ok(), "absent, not short");
    theorem::all(&cfg).unwrap();
}

/// **The checks move nothing, at the LAST check too** (section 7). The whole configuration is
/// compared, not a chosen field: a claim about everything is asserted about everything.
///
/// The declarations check is the last one, so a cost charged too early would still be charged when
/// it refuses.
#[test]
fn a_refusal_at_the_last_check_moves_nothing() {
    let mut cfg = world();
    let p = root(
        &mut cfg,
        "p",
        Grant::new()
            .with_bare_cap(SPAWN)
            .with_cap("fs", mount("/"))
            .with_bound(RUNS_SPAWNED, fin(5))
            .with_bound(LIVE_RUNS, fin(5)),
    );
    let needs = microbe_core::spore::Spore::named("c").optionally_at_least(
        "fs",
        "mount",
        Val::Paths(["/data".into()].into()),
    );
    let before = cfg.clone();

    // every earlier check passes: the capability is held, it is narrower than the parent's, and
    // the spawn's cost fits. Only the declared field floor refuses.
    let narrow = Grant::new().with_cap("fs", mount("/data/x"));
    assert_eq!(
        t::open(&mut cfg, p, "needs", &needs, &narrow).unwrap_err().token,
        Token::PreconditionFailed
    );
    assert!(cfg.state_eq(&before), "a refusal at the last check changed the configuration");
    theorem::all(&cfg).unwrap();
}

/// **`call` is `start` then `join`** (D30), and the pair is what lets a parent hold a handle
/// without being blocked: it can `close` a child it started, which a parent inside `call` could
/// not, being in no position to make a call at all.
#[test]
fn start_and_join_are_what_call_is_made_of() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));
    let kid = t::open(&mut cfg, p, "kid", &spore("kid"), &Grant::new()).unwrap();

    // G10 is the whole guard on both: section 7 refuses neither a join with nothing started nor a
    // start against a run already working, so neither is refused here.
    assert_eq!(t::join(&mut cfg, p, kid).unwrap(), Vec::<String>::new(), "nothing was started");

    t::start(&mut cfg, p, kid, vec!["x".into()]).expect("G10 holds, and nothing else is checked");
    t::start(&mut cfg, p, kid, vec!["y".into()]).expect("a second start overwrites the first");

    // the parent is not blocked, so it can still act on its child
    assert_eq!(t::join(&mut cfg, p, kid).unwrap(), vec!["y".to_string()]);
    assert_eq!(t::call_run(&mut cfg, p, kid, vec!["z".into()]).unwrap(), vec!["z".to_string()]);
    t::close(&mut cfg, p, kid).expect("its parent may end it");
    theorem::all(&cfg).unwrap();
}

/// **Outstanding work is not the configuration at all** -- section 7 lists no such term, so a run
/// carrying work is the same configuration as the same run idle.
///
/// This is what licenses `start` and `join` having no guard but G10. A transition is a function of
/// the configuration; were the bit compared here, the two would be guarded on something section 7
/// does not record, and `state_eq` would be asserting a term the prose never gave it.
#[test]
fn outstanding_work_is_not_the_configuration() {
    let mut cfg = world();
    let p = root(&mut cfg, "p", Grant::new().with_bare_cap(SPAWN));
    let kid = t::open(&mut cfg, p, "kid", &spore("kid"), &Grant::new()).unwrap();
    let idle = cfg.clone();

    t::start(&mut cfg, p, kid, vec!["x".into()]).unwrap();
    assert!(cfg.state_eq(&idle), "starting work moved nothing section 7 records");

    let mut other = idle.clone();
    t::start(&mut other, p, kid, vec!["something else entirely".into()]).unwrap();
    assert!(cfg.state_eq(&other), "nor does what the work is");

    t::join(&mut cfg, p, kid).unwrap();
    assert!(cfg.state_eq(&idle), "and joining moves nothing either");
}
