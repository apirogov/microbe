//! Section 7's transitions. Every change to a configuration is one of these.
//!
//! A transition whose guard would be violated **does not occur**: the guards are preconditions.
//! A guard a caller can drive into is returned as a [`Violation`] naming it rather than performed
//! as a partial move. A structural guard -- one no caller can reach, for the reason given where it
//! is cited -- has no variant, and a guard whose failure is a refusal answers with section 5's
//! vocabulary instead. No count is given here: it has gone stale twice.
//!
//! **G1 is held by the type system.** Every amount below is a `u64`, so a negative one cannot be
//! supplied at all, which is stronger than checking for it. The guard is still named here because
//! the spec names it and T1's proof leans on it.

use crate::config::{Config, Handle, Run, RunId, Spent, Values};
use crate::grant::{CapName, FieldName, Grant, Operation, QuantName, permits};
use crate::quantity::{ELAPSED, Kind, LIVE_RUNS, RUNS_SPAWNED, SPAWN, SPAWN_NAMES};
use crate::shape::{Amount, Val};
use crate::spore::Spore;
use crate::token::{Answer, Reason, Refusal};
use std::collections::{BTreeMap, BTreeSet};

/// A guard that would have been violated, named as section 7 names it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Violation {
    /// A spend exceeds what it draws from -- the hold, or the balance.
    G2,
    /// A `take` exceeds the balance of the meter it draws from.
    G4,
    /// A `release` exceeds what **this run** currently holds.
    G5,
    /// A run moved a capability's own dimension of its own accord (D51). Only the ambient three
    /// are a run's to move; a capability's move where that capability is called.
    G13,
}

// Every transition section 7 has is below. The installed set is in none of them: a configuration is
// born with the set its declarations fix and keeps it for life (D44).

// --- call -------------------------------------------------------------------------------------

/// **A call reserves nothing** (D53): what it spends is charged as it spends it. So these steps
/// decide only whether the call may happen, and none of them moves a term.
pub fn call(cfg: &mut Config, run: RunId, op: &Operation) -> Answer<()> {
    call_on(cfg, run, op, None)
}

/// The same, for an operation whose arguments carry a **handle** -- spawn's `start`, `join` and
/// `close`. G10 is checked at step 3, with the other authority checks and before the dispatch, so a
/// refusal costs nothing (D50) and a caller that does not hold spawn learns nothing about the
/// handle it passed.
fn call_on(cfg: &mut Config, run: RunId, op: &Operation, handle: Option<Handle>) -> Answer<()> {
    // 1. The NAME first, because every check after it reads that capability's declarations and a
    //    caller that does not hold it must learn nothing about it (D26). Were the figures check
    //    first, its answer would turn on whether the named dimension exists, and a run could map a
    //    capability it was never granted by watching which token came back.
    let eff = cfg.grant_of(run);
    if !eff.holds_cap(&op.cap) {
        return Err(Refusal::denied(Reason::Capability(op.cap.clone())));
    }

    // 2. what the grant allows of the operation, which names the field that did not fit
    permits(&cfg.decls, eff.restriction(&op.cap), op).map_err(Refusal::denied)?;

    // 3. **G10**, where an argument is a handle: only the run that spawned the target may use it
    //    (D31). Authority like the two above, and before the dispatch, so a refusal costs nothing.
    if let Some(target) = handle
        && !cfg.may_use(run, target)
    {
        return Err(Refusal::denied(Reason::Handle));
    }

    // 4. dispatch. Nothing is held, so nothing is given back.
    Ok(())
}

// --- spend ------------------------------------------------------------------------------------

/// A **budget** only, and one form: against the run's applicable meter. A call reserves nothing
/// (D53), so nothing names a call here -- `fuel` as a guest runs, whatever a capability's code
/// reports while answering a call, and the one `runs spawned` that `admit` charges all take the
/// same route.
pub fn spend(cfg: &mut Config, run: RunId, q: &str, amount: u64) -> Result<(), Violation> {
    // A **budget** only, as section 7's `spend` says. Spending a ceiling adds to `in use` with no
    // holding behind it, and T3 reads a ceiling's `in use` as the sum of its holdings -- so an
    // unchecked kind here is not a looser model but a broken theorem.
    if cfg.decls.quants.get(q).is_some_and(|k| *k != Kind::Budget) {
        return Err(Violation::G13);
    }
    // G3: where the run is unmetered there is nothing to draw from and nothing to check -- the
    // spend moves nothing and is not refused.
    let Some(owner) = cfg.applicable(run, q) else { return Ok(()) };

    // G2: a spend does not exceed the balance it draws from. One form, since a call reserves
    // nothing (D53) -- what it spends is charged as it spends it.
    let m = cfg.meter(owner, q).expect("applicable meter exists");
    if m.balance < amount {
        return Err(Violation::G2);
    }
    let m = cfg.meter_mut(owner, q).expect("applicable meter exists");
    m.balance -= amount;
    m.in_use += amount;
    cfg.journal.push(Spent { quantity: q.into(), amount, at: owner });
    Ok(())
}

// --- take / release ---------------------------------------------------------------------------

/// G13 for `take` and `release`: **a ceiling, and not `live runs`.**
///
/// A run moves `memory` as it grows and frees it, and any ceiling a capability declares, which
/// that capability's code moves while answering a call to it (D55) -- the same terms on which
/// `spend` reaches that capability's budget, section 7 modelling the move and not the dispatch
/// that makes it. `live runs` is the exception: it moves at `admit` and `terminate` through
/// [`take_against`], because a run that released the slot it occupies could then spawn its whole
/// allowance while still alive, and G5 would say nothing, since it holds exactly one.
///
/// Asking the KIND is the point. The predicate that asked what declares a name answered the same
/// way for `fuel`, for a misspelling and for `memory`, so every ambient budget passed a ceiling's
/// transition and T3 broke on the spend that followed.
fn is_the_runs_to_move(cfg: &Config, q: &str) -> bool {
    q != LIVE_RUNS && cfg.decls.kind(q) == Some(Kind::Ceiling)
}

pub fn take(cfg: &mut Config, run: RunId, q: &str, amount: u64) -> Result<(), Violation> {
    if !is_the_runs_to_move(cfg, q) {
        return Err(Violation::G13);
    }
    let Some(owner) = cfg.applicable(run, q) else { return Ok(()) }; // G3
    take_against(cfg, run, q, amount, owner)
}

/// The same move with the applicable meter already resolved, for the callers that computed it --
/// `take` above and `admit`'s charge for the child's own slot. Not public: it passes no kind check,
/// so reaching it from outside would be a way around G13.
pub(crate) fn take_against(
    cfg: &mut Config,
    run: RunId,
    q: &str,
    amount: u64,
    owner: RunId,
) -> Result<(), Violation> {
    let Some(m) = cfg.meter(owner, q) else { return Ok(()) }; // G3
    if m.balance < amount {
        return Err(Violation::G4); // what makes a ceiling bound a ceiling
    }
    let m = cfg.meter_mut(owner, q).expect("checked just above");
    m.balance -= amount;
    m.in_use += amount;
    if let Some(r) = cfg.runs.get_mut(&run) {
        r.holdings.entry(q.into()).or_default().push((amount, owner));
    }
    Ok(())
}

/// Returns `amount` to **the meter `take` drew from**, which is the releasing run's applicable
/// meter for the quantity.
pub fn release(cfg: &mut Config, run: RunId, q: &str, amount: u64) -> Result<(), Violation> {
    if !is_the_runs_to_move(cfg, q) {
        return Err(Violation::G13); // D51, as for `take`
    }
    let held: u64 = cfg
        .runs
        .get(&run)
        .and_then(|r| r.holdings.get(q))
        .map_or(0, |v| v.iter().map(|(a, _)| a).sum());
    // G5: one silent sibling cannot release another's.
    if held < amount {
        return Err(Violation::G5);
    }
    let mut left = amount;
    let mut give: Vec<(u64, RunId)> = Vec::new();
    if let Some(v) = cfg.runs.get_mut(&run).and_then(|r| r.holdings.get_mut(q)) {
        while left > 0 {
            let (a, owner) = v.last_mut().expect("held >= amount, checked above");
            let n = left.min(*a);
            *a -= n;
            left -= n;
            give.push((n, *owner));
            if *a == 0 {
                v.pop();
            }
        }
    }
    for (n, owner) in give {
        if let Some(m) = cfg.meter_mut(owner, q) {
            m.in_use -= n;
            m.balance += n;
        }
    }
    Ok(())
}

// --- admit ------------------------------------------------------------------------------------

/// Reached as the dispatch of a `call` on the spawn capability, or, at a root, as the incubator's
/// answer to the operator's request, which is not a capability call.
///
/// Checks in order, and a failure is a refusal in section 5's vocabulary. **The checks move
/// nothing**: a refusal at any of them leaves the configuration unchanged.
pub fn admit(cfg: &mut Config, parent: RunId, spore: &Spore, requested: &Grant) -> Answer<Handle> {
    let declared: BTreeSet<CapName> = spore.declared();

    // Normalized first, and EVERY check below reads the normalized form. A bound written at
    // `unbounded` is the same grant as no bound at all (D8), so normalizing deletes it and there is
    // nothing left to refuse; a bound that survives is finite, which is the case D18's refusal is
    // for. Reading the raw request instead made the answer depend on how the grant was spelled,
    // which section 4's canonical form forbids.
    let grant = requested.clone().normalize(&cfg.decls);

    let g_eff = cfg.grant_of(parent);
    let path: Vec<Grant> = cfg.path(parent).into_iter().map(|r| cfg.grant_of(r)).collect();
    let path_refs: Vec<&Grant> = path.iter().collect();

    // 0. The request is a grant at all. A field paired with a value of the wrong shape cannot be
    //    compared against anything -- it is neither narrower nor wider -- so this precedes every
    //    check that compares, and nothing downstream has to carry the case.
    if let Some((c, f)) = grant.malformed_field(&cfg.decls) {
        return Err(Refusal::unmet(Reason::Field(c, f)));
    }
    // Handing over what the code never asked for is the same kind of mistake, in two shapes: a
    // bound on a capability the grant does not name, and a capability the manifest never declared.
    // Both are refused so the parent deletes them rather than never learning they did nothing
    // (D18).
    if let Some(q) = grant.bound_without_capability(&cfg.decls) {
        return Err(Refusal::unmet(Reason::Quantity(q)));
    }
    // A run occupies one unit of the ceiling it is under (D49), so a stated zero asks for a run
    // with no room to exist. Own terms, like the two above: no limit ran out, and nothing it is
    // compared against could make it satisfiable.
    if grant.states(LIVE_RUNS) == Some(Amount::Finite(0)) {
        return Err(Refusal::unmet(Reason::Quantity(LIVE_RUNS.into())));
    }
    if let Some(c) = grant.cap_not_declared(&declared) {
        return Err(Refusal::unmet(Reason::Capability(c)));
    }

    // 1. Authority -- the narrowing invariant. This is the whole of the invariant; the two checks
    //    below are not part of it.
    if !grant.caps_le(&g_eff, &cfg.decls) {
        // Each capability with ITS OWN stated restriction. A bare one puts every field at top, so
        // it asks whether the capability would be permitted unrestricted -- a harder question, and
        // one a legitimately narrowed capability fails while the real culprit goes unnamed.
        let c = grant
            .cap_names()
            .find(|c| {
                let r = grant.restriction(c).cloned().unwrap_or_default();
                !Grant::new().with_cap(c, r).caps_le(&g_eff, &cfg.decls)
            })
            .cloned()
            .unwrap_or_else(|| grant.cap_names().next().cloned().unwrap_or_default());
        return Err(Refusal::denied(Reason::Capability(c)));
    }
    for (q, kind) in &cfg.decls.quants {
        let Some(stated) = grant.states(q) else { continue };
        if *kind == Kind::Deadline {
            continue; // resolved and compared as a point, below
        }
        let binding = crate::grant::binding_bound(&path_refs, q);
        // Less what the holder PERMANENTLY occupies of it (D52): one for `live runs` under a run,
        // which holds its own slot for life (D49), and zero for every other ceiling and at the
        // operator, which is no run. Transient occupancy -- a parent's current `memory` -- is the
        // reservation check's business, since the parent can free it.
        let permanent = u64::from(q == LIVE_RUNS && parent != crate::config::OPERATOR);
        let too_wide = match binding {
            Amount::Unbounded => false,
            Amount::Finite(b) => stated > Amount::Finite(b.saturating_sub(permanent)),
        };
        if too_wide {
            return Err(Refusal::denied(Reason::Quantity(q.clone())));
        }
    }
    if let Some(Amount::Finite(d)) = grant.states(ELAPSED) {
        let point = cfg.now + d;
        if cfg.parent_point(parent).is_some_and(|p| point > p) {
            return Err(Refusal::denied(Reason::Quantity(ELAPSED.into())));
        }
    }

    // 2. The spawn's own cost, where the parent has an *applicable* meter for the dimension. The
    //    operator is a parent like any other here: a cap on what it admits across everything is a
    //    bound it holds itself to, drawn on by every root run (D27).
    let cost_meter = |q: &str| cfg.applicable(parent, q);
    // G2 for the spend. `live runs` is NOT here: the child's slot comes out of its own applicable
    // meter, which is its own where it states the bound, so the check for it is below (D49).
    if let Some(owner) = cost_meter(RUNS_SPAWNED)
        && cfg.meter(owner, RUNS_SPAWNED).is_some_and(|m| m.balance < 1)
    {
        return Err(Refusal::exhausted(RUNS_SPAWNED));
    }

    // 3. The child's reservations, against that meter's balance **as the cost above leaves it**,
    //    so a child cannot reserve the balance its own spawn is about to consume (G8).
    for q in cfg.decls.quants.keys() {
        if !cfg.is_reservable(q) {
            continue;
        }
        let Some(Amount::Finite(b)) = grant.states(q) else { continue };
        let Some(owner) = cfg.applicable(parent, q) else { continue };
        let Some(m) = cfg.meter(owner, q) else { continue };
        let spent_here = u64::from(q == RUNS_SPAWNED);
        if b > m.balance.saturating_sub(spent_here) {
            return Err(Refusal::exhausted(q));
        }
    }

    // 3b. **G4, the child's own slot** (D49), where it states no bound and so joins its parent's
    //     pool. Where it states one, the slot is the first unit of its own meter, which the
    //     strictly-narrower rule in step 1 has already made room for.
    match grant.states(LIVE_RUNS) {
        Some(_) => {}
        None => {
            if let Some(owner) = cost_meter(LIVE_RUNS)
                && cfg.meter(owner, LIVE_RUNS).is_some_and(|m| m.balance < 1)
            {
                return Err(Refusal::exhausted(LIVE_RUNS));
            }
        }
    }

    // 4. Declarations.
    for c in spore.requires.keys() {
        if !grant.holds_cap(c) {
            return Err(Refusal::unmet(Reason::Capability(c.clone())));
        }
    }
    // A field floor binds where the capability is **granted**, required or optional alike (D36).
    // An optional capability nobody granted is simply absent, which is what optional means; one
    // granted below its floor is refused rather than quietly dropped, so a parent is never
    // surprised by a capability it handed over going unused.
    for (c, minima) in spore.minima_by_capability() {
        if !grant.holds_cap(c) {
            continue;
        }
        let empty = crate::grant::Restriction::new();
        let r = grant.restriction(c).unwrap_or(&empty);
        for (f, floor) in minima {
            let Some(u) = cfg.decls.caps.get(c).and_then(|d| d.fields.get(f)) else { continue };
            let have = r.get(f).cloned().unwrap_or_else(|| u.top());
            if !u.le(floor, &have) {
                return Err(Refusal::unmet(Reason::Field(c.clone(), f.clone())));
            }
        }
    }

    // Every check having passed, the state moves.

    // The child first, since the next step has it take.
    let deadline = match grant.states(ELAPSED) {
        Some(Amount::Finite(d)) => Some(cfg.now + d),
        // Silent, or an explicit unbounded: the parent's point survives the meet (T7).
        _ => cfg.parent_point(parent),
    };
    let child = cfg.fresh_run();
    cfg.runs.insert(
        child,
        Run {
            grant: grant.clone(),
            parent,
            spore: spore.digest.clone(),
            // Nothing outstanding until the first `start`: `open` creates a run, and arguments
            // arrive with the work put through it (D30).
            outstanding: None,
            meters: BTreeMap::new(),
            holdings: BTreeMap::new(),
            deadline,
        },
    );

    // Then the spawn's own cost.
    if let Some(owner) = cfg.applicable(parent, RUNS_SPAWNED) {
        let m = cfg.meter_mut(owner, RUNS_SPAWNED).expect("applicable meter exists");
        m.balance -= 1;
        m.in_use += 1;
        cfg.journal.push(Spent { quantity: RUNS_SPAWNED.into(), amount: 1, at: owner });
    }
    // Then the child's meters, for which the cost just charged has left room.
    let reservable: Vec<(QuantName, u64)> = cfg
        .decls
        .quants
        .keys()
        .filter(|q| cfg.is_reservable(q))
        .filter_map(|q| match grant.states(q) {
            Some(Amount::Finite(b)) => Some((q.clone(), b)),
            _ => None, // an explicit unbounded normalizes to silence and takes no reservation
        })
        .collect();
    for (q, b) in reservable {
        let out_of = cfg.applicable(parent, &q);
        if let Some(owner) = out_of {
            let m = cfg.meter_mut(owner, &q).expect("applicable meter exists");
            debug_assert!(m.balance >= b, "G8: step 3 compared this bound against this balance");
            m.balance -= b;
            m.held += b;
        }
        cfg.open_meter(child, &q, b, out_of);
    }

    // **Last the child's own slot** (D49): it occupies one unit of the ceiling it is under, itself
    // included. Taken against ITS applicable meter -- its own where it just opened one, and
    // otherwise the nearest ancestor's -- which is why this comes after the meters exist.
    if let Some(owner) = cfg.applicable(child, LIVE_RUNS) {
        take_against(cfg, child, LIVE_RUNS, 1, owner).expect("checked above");
    }
    Ok(child)
}

/// The spawn capability's three operations (D30). Calling a microbe is an ordinary capability
/// call: each of these takes the `call` transition's steps and then dispatches.
///
/// One-shot is [`open`] then [`call_run`] then [`close`], fused -- D7's "sugar at the
/// realization's API surface" rather than a fourth mechanism.
fn spawn_op(
    cfg: &mut Config,
    run: RunId,
    name: &str,
    handle: Option<Handle>,
    demands: BTreeMap<FieldName, Val>,
) -> Answer<()> {
    let op = Operation { cap: SPAWN.into(), name: name.into(), demands };
    // Both of the capability's dimensions are decided inside the dispatch rather than in the
    // call's steps, so the call carries no figure for either.
    call_on(cfg, run, &op, handle)
}

/// `open` -- spawn a run and return a handle to it. Its dispatch is `admit`.
///
/// **`named` is what `spawn` narrows along.** The offered set bounds what exists to be spawned
/// and is the same for every run in the tree; this bounds which of them *this* run may bring
/// into being, which nothing else does. A grant that states no `names` is unnarrowed, so a run
/// granted `spawn` plainly may name anything it was offered.
pub fn open(
    cfg: &mut Config,
    run: RunId,
    named: &str,
    spore: &Spore,
    requested: &Grant,
) -> Answer<Handle> {
    let demands = BTreeMap::from([(
        SPAWN_NAMES.to_string(),
        Val::Names(BTreeSet::from([named.to_string()])),
    )]);
    spawn_op(cfg, run, "open", None, demands)?;
    admit(cfg, run, spore, requested)
}

/// `start` -- hand a live one arguments and return at once.
///
/// **G10**: only the run that spawned the target may use its handle (D31). A handle naming a run
/// the caller did not spawn is `denied`, which is what makes forging one pointless.
pub fn start(cfg: &mut Config, run: RunId, target: Handle, arguments: Values) -> Answer<()> {
    spawn_op(cfg, run, "start", Some(target), BTreeMap::new())?;
    let r = cfg.runs.get_mut(&target).expect("G10 at step 3 checked it is live");
    // G10 is the whole guard. Section 7 refuses a `start` against a run already working nowhere,
    // and its configuration carries no term one could be refused on, so the arguments are simply
    // the ones now outstanding.
    r.outstanding = Some(arguments);
    Ok(())
}

/// `join` -- wait for started work and take its result.
///
/// **G10 is the whole guard**, as for `start`. What a joiner sees when the run it joined was ended
/// underneath it is section 11's, so nothing here answers it.
pub fn join(cfg: &mut Config, run: RunId, target: Handle) -> Answer<Values> {
    spawn_op(cfg, run, "join", Some(target), BTreeMap::new())?;
    let r = cfg.runs.get_mut(&target).expect("G10 at step 3 checked it is live");
    // The mock's whole guest: a run hands back what it was started with, and nothing where nothing
    // was started. What matters to the model is that a result crosses at all, and when.
    Ok(r.outstanding.take().unwrap_or_default())
}

/// The synchronous form, which is `start` then `join` (D30) -- sugar, and no fifth operation.
pub fn call_run(cfg: &mut Config, run: RunId, target: Handle, arguments: Values) -> Answer<Values> {
    start(cfg, run, target, arguments)?;
    join(cfg, run, target)
}

/// `close` -- end it. The parent's own act, which D30 already allowed and which had no API.
pub fn close(cfg: &mut Config, run: RunId, target: Handle) -> Answer<()> {
    spawn_op(cfg, run, "close", Some(target), BTreeMap::new())?;
    terminate(cfg, target);
    Ok(())
}

// --- terminate --------------------------------------------------------------------------------

/// Ends `run` and every run below it.
pub fn terminate(cfg: &mut Config, run: RunId) {
    let dying = cfg.subtree_deepest_first(run);

    // 1. Release everything each terminating run currently holds on every ceiling, each against
    //    the meter it was taken against -- which is how a ceiling stops ratcheting.
    for &r in &dying {
        let holdings: Vec<(QuantName, Vec<(u64, RunId)>)> =
            cfg.runs.get(&r).map(|x| x.holdings.clone().into_iter().collect()).unwrap_or_default();
        for (q, entries) in holdings {
            for (amount, owner) in entries {
                if let Some(m) = cfg.meter_mut(owner, &q) {
                    m.in_use -= amount;
                    m.balance += amount;
                }
            }
            if let Some(x) = cfg.runs.get_mut(&r) {
                x.holdings.remove(&q);
            }
        }
    }

    // 3. Deepest first: settle each meter into the one its delegation hold came from. Order
    //    matters -- shallowest first would credit a grandchild's spending to a meter already gone.
    for &r in &dying {
        let meters: Vec<(QuantName, crate::config::Meter)> =
            cfg.runs.get(&r).map(|x| x.meters.clone().into_iter().collect()).unwrap_or_default();
        for (q, m) in meters {
            let Some(up) = m.opened_out_of else {
                // Nothing above to settle into, so this meter's consumption goes nowhere -- and
                // its ledger entries go with it rather than outliving the meter they describe.
                cfg.journal.retain(|e| !(e.at == r && e.quantity == q));
                continue;
            };
            let kind = cfg.decls.kind(&q);
            if let Some(parent) = cfg.meter_mut(up, &q) {
                parent.held -= m.bound;
                match kind {
                    Some(Kind::Budget) => {
                        parent.in_use += m.in_use;
                        parent.balance += m.bound - m.in_use;
                    }
                    // Step 2 emptied `in_use`, so the whole hold returns.
                    _ => parent.balance += m.bound,
                }
            }
            // The ledger re-attributes with it, so a disagreement is a real defect and not a
            // bookkeeping difference between the two.
            for e in &mut cfg.journal {
                if e.at == r && e.quantity == q {
                    e.at = up;
                }
            }
        }
    }

    // 4. Remove the runs.
    for r in dying {
        cfg.runs.remove(&r);
    }
}

/// Advance the ambient clock.
///
/// Section 7 has no such transition and no clock in its configuration: the clock advances on its
/// own, and this is the harness moving it so a deadline can be reached at all. That is why
/// `state_eq` strips `now` -- two configurations differing only in the time are the same one.
pub fn tick(cfg: &mut Config, by: u64) {
    cfg.now += by;
}
