//! Section 7's theorems, as invariants checkable after **every** transition.
//!
//! T1 is the one a realization must be held to; T2 and T3 are the lemmas it rests on. They are
//! kept apart here for the reason the section gives: an accounting identity holds under almost
//! any wrong model, so T2 passing is evidence of very little on its own.
//!
//! **How much independence T3 actually has.** Its `held` clause and a ceiling's `in use` are
//! recomputed from the live structure and owe the meter nothing. A budget's `in use` is checked
//! against a journal written at the same moment as the meter, from the same figure, so it catches
//! a term updated on one side and not the other but **not** a wrong figure computed once and
//! recorded twice. Section 7's T3 proof says why `terminate` is where it has real independence.

use crate::config::Config;
use crate::quantity::{ELAPSED, Kind};
use crate::shape::Amount;

pub type Check = Result<(), String>;

/// Every theorem, in one call. A randomized walk runs this after each step.
pub fn all(cfg: &Config) -> Check {
    t1_safety(cfg)?;
    t2_conservation(cfg)?;
    t3_accuracy(cfg)?;
    t4_run_edges(cfg)?;
    a_stated_bound_opens_its_own_meter(cfg)?;
    t7_deadline_collapse(cfg)?;
    t8_grants_name_only_installed(cfg)?;
    journal_points_at_a_live_meter(cfg)?;
    Ok(())
}

/// **T1 -- Safety. A bound bounds.** For every meter, `held + in use <= the bound it was opened
/// at`; equivalently its balance is never negative.
pub fn t1_safety(cfg: &Config) -> Check {
    for (r, q, m) in cfg.all_meters() {
        {
            let used = m.held.checked_add(m.in_use).ok_or("held + in use overflowed")?;
            if used > m.bound {
                return Err(format!(
                    "T1: run {r} meter {q}: held {} + in use {} > bound {}",
                    m.held, m.in_use, m.bound
                ));
            }
        }
    }
    Ok(())
}

/// **T2 -- Conservation.** `balance + held + in use = the bound the meter was opened at`.
pub fn t2_conservation(cfg: &Config) -> Check {
    for (r, q, m) in cfg.all_meters() {
        {
            let sum = m.balance + m.held + m.in_use;
            if sum != m.bound {
                return Err(format!(
                    "T2: run {r} meter {q}: {} + {} + {} != {}",
                    m.balance, m.held, m.in_use, m.bound
                ));
            }
        }
    }
    Ok(())
}

/// **T3 -- Accuracy. A meter's terms say what they are.**
///
/// Recomputed from the configuration, not from the meter. `held` is the sum of the holds
/// outstanding against it -- those of live calls, and the delegation hold of each live run whose
/// meter was opened out of it. A **ceiling**'s `in use` is the sum of the holdings taken against
/// it. A **budget**'s is the journal. How much independence that buys is in this module's own doc
/// and is less than the word suggests: only `terminate`'s re-attribution moves the journal and the
/// meter by different code paths.
pub fn t3_accuracy(cfg: &Config) -> Check {
    for (owner, q, m) in cfg.all_meters() {
        {
            // A call reserves nothing (D53), so the only hold against a meter is the delegation
            // hold of each live run whose own meter was opened out of it.
            let want_held: u64 = cfg
                .runs
                .values()
                .filter_map(|r| r.meters.get(q))
                .filter(|sub| sub.opened_out_of == Some(owner))
                .map(|sub| sub.bound)
                .sum();
            if m.held != want_held {
                return Err(format!(
                    "T3 held: run {owner} meter {q}: recorded {} but delegations hold {want_held}",
                    m.held
                ));
            }

            let want_in_use = match cfg.decls.kind(q) {
                Some(Kind::Ceiling) => cfg
                    .runs
                    .values()
                    .filter_map(|r| r.holdings.get(q))
                    .flatten()
                    .filter(|(_, against)| *against == owner)
                    .map(|(a, _)| a)
                    .sum(),
                _ => cfg
                    .journal
                    .iter()
                    .filter(|e| e.quantity == *q && e.at == owner)
                    .map(|e| e.amount)
                    .sum(),
            };
            if m.in_use != want_in_use {
                return Err(format!(
                    "T3 in use: run {owner} meter {q}: recorded {} but structure says {want_in_use}",
                    m.in_use
                ));
            }
        }
    }
    Ok(())
}

/// **Every recorded spend lands in a meter that exists.**
///
/// T3 walks the meters and asks the journal what they should hold. That leaves the other direction
/// open: a spend recorded against a run with no meter for the quantity is compared with nothing and
/// is invisible. G3 says an unmetered spend moves nothing, so it should record nothing either.
pub fn journal_points_at_a_live_meter(cfg: &Config) -> Check {
    for e in &cfg.journal {
        match cfg.meter(e.at, &e.quantity) {
            Some(_) => {}
            None => {
                return Err(format!(
                    "a spend of {} on {} is recorded at run {}, which holds no meter for it",
                    e.amount, e.quantity, e.at
                ));
            }
        }
    }
    Ok(())
}

/// **T4 -- Confinement.** For every run, every ancestor and every capability,
/// `restr_r(c) <= restr_a(c)`. No run holds authority no ancestor held.
///
/// One theorem, two cases holding for different reasons. The **run-to-run** edge is this function:
/// both grants are fixed at admission and admission compared them. The **operator** edge is
/// [`t8_grants_name_only_installed`], which is the same predicate said the other way -- the
/// operator's grant is every installed name at top, so being no wider than it is being installed.
pub fn t4_run_edges(cfg: &Config) -> Check {
    for &r in cfg.runs.keys() {
        let mine = cfg.runs[&r].grant.clone();
        for a in cfg.path(r) {
            if a == r || a == crate::config::OPERATOR {
                continue;
            }
            if !mine.caps_le(&cfg.grant_of(a), &cfg.decls) {
                return Err(format!("T4: run {r} holds a capability wider than ancestor {a}"));
            }
        }
    }
    Ok(())
}

/// **Every grant names only installed capabilities**, which is also T4's edge to the operator.
///
/// Section 7's **T8**. The operator's grant is derived from the installed set and every run's is no
/// wider than its parent's, so every name in every grant is one the installed set holds -- which it
/// holds for the incubator's whole life (D44). Every capability a run can call or hand on therefore
/// has something to answer it.
///
/// **One predicate, not two.** T4's operator edge asks whether every run's grant is `caps_le` the
/// operator's top, and that top is every installed name *at top*: a restriction is always `<=` top,
/// so the comparison reduces to whether the names are installed, which is this. A second checker
/// phrased the other way was deleted rather than kept as corroboration -- it could only ever agree,
/// and two checkers for one claim read as twice the coverage. Verified by exempting the operator
/// from `admit`'s comparison with that checker stubbed: this one catches it alone.
pub fn t8_grants_name_only_installed(cfg: &Config) -> Check {
    let installed = cfg.installed();
    for (&r, run) in &cfg.runs {
        for c in run.grant.cap_names() {
            if !installed.contains(c) {
                return Err(format!("run {r} names {c}, which is not installed"));
            }
        }
    }
    Ok(())
}

/// **A stated bound opens its own meter at exactly that bound**, so what it reserved sits in
/// neither its parent's balance nor any sibling's.
///
/// This is the half a configuration can show of section 7's drawers rule -- carrying no theorem
/// number, since it follows from the definitions of *drawer* and *applicable meter* rather than
/// from any transition or guard. The rule's content, that only a drawer's act lowers a balance, is
/// a claim about transitions that no single configuration witnesses; the suite carries that half,
/// comparing balances across each step against drawers derived from `path` and `meter` rather than
/// from `applicable`.
pub fn a_stated_bound_opens_its_own_meter(cfg: &Config) -> Check {
    for (&r, run) in &cfg.runs {
        for q in run.grant.bound_names() {
            if !cfg.is_reservable(q) {
                continue;
            }
            let Some(Amount::Finite(b)) = run.grant.states(q) else { continue };
            match run.meters.get(q) {
                Some(m) if m.bound == b => {}
                Some(m) => {
                    return Err(format!(
                        "drawers: run {r} states {q} = {b} but its meter opened at {}",
                        m.bound
                    ));
                }
                None => {
                    return Err(format!(
                        "drawers: run {r} states {q} = {b} and holds no meter for it"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// **T7 -- Deadline collapse.** A run's binding bound on elapsed real time is its own resolved
/// point, so no run outlives its parent's point.
pub fn t7_deadline_collapse(cfg: &Config) -> Check {
    for (&r, run) in &cfg.runs {
        let up = match cfg.runs.get(&run.parent) {
            Some(p) => p.deadline,
            None => cfg.operator_point, // a root: its parent is the operator
        };
        match (run.deadline, up) {
            (Some(mine), Some(theirs)) if mine > theirs => {
                return Err(format!("T7: run {r} resolved to {mine}, past its parent's {theirs}"));
            }
            (None, Some(theirs)) => {
                return Err(format!("T7: run {r} has no point though its parent has {theirs}"));
            }
            _ => {}
        }
        // The theorem is an EQUALITY with the meet, so a silent run must hold its parent's point
        // exactly -- not merely no later than it. A one-sided test would accept a point earlier
        // than the one admission recorded, which is a different configuration and not this claim.
        if !matches!(run.grant.states(ELAPSED), Some(Amount::Finite(_))) && run.deadline != up {
            return Err(format!(
                "T7: run {r} states no duration, so its point is its parent's {up:?}, not {:?}",
                run.deadline
            ));
        }
    }
    Ok(())
}
