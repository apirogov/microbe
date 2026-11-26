//! The run tree: what section 7 holds while a run is alive.
//!
//! **A single run is already a tree.** The operator sits at the root, one run is admitted under
//! it, and the only thing a spawned child will add is a second edge. So this is not scaffolding
//! for a feature that does not exist yet: it is where [`Limits`] stop being numbers handed
//! straight to wasmtime and become **meters**, which is what lets `microbe` run its trees in
//! `microbe-core` rather than hold a second reading of what a bound means.
//!
//! What is wired, and what is not:
//!
//! | quantity | kind | who decides |
//! | --- | --- | --- |
//! | `memory` | ceiling | **the meter**. [`crate::limits::RunLimiter`] answers every growth with [`Tree::take`], so the bound has one copy |
//! | `fuel` | budget | wasmtime, which traps inside execution where nothing here can intervene. The meter records what was consumed |
//! | `elapsed` | deadline | the epoch ticker and the outer timeout. No meter: section 7's clock is not advanced, and a deadline nothing moves against is a number nobody reads |
//!
//! `fuel`'s meter is bookkeeping for one run and becomes a decision for two: a child's fuel
//! reservation comes out of the balance its parent has left. That is the shape of the migration
//! -- each quantity moves from "the host compares it" to "the meter is it" as something needs the
//! tree rather than the number.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::manifest::Manifest;

use microbe_core::config::{Config, Handle, OPERATOR};
use microbe_core::grant::{Decls, Grant};
use microbe_core::quantity::{FUEL, LIVE_RUNS, MEMORY, RUNS_SPAWNED, SPAWN};
use microbe_core::shape::{Amount, Universe, Val};
use microbe_core::spore::Spore;
use microbe_core::token::{Reason, Refusal};
use microbe_core::transition::{self, Violation};

use crate::limits::Limits;

/// One run's view of the configuration it lives in.
///
/// **The configuration is shared and the handle is not.** A spawned child is a run in its
/// parent's tree, not a tree of its own -- that is the whole of subtree accounting, and holding
/// a second `Config` for a child would be two readings of one balance. So every run that is
/// alive at once holds a `Tree` pointing at the same configuration, each remembering only which
/// run it is.
///
/// The lock is held for one transition at a time and **never across an await**. A transition is
/// arithmetic over a map, so there is nothing to wait for inside one; a child's actual *running*
/// happens with no lock held, and reaches back in for each meter movement.
#[derive(Debug, Clone)]
pub struct Tree {
    cfg: Arc<Mutex<Config>>,
    me: Handle,
}

impl Tree {
    /// Admit the run this host is about to start, under an operator that states no bounds.
    ///
    /// D8 makes an omitted bound the normal case, and a host not itself running under a budget has
    /// nothing to hold back, so every meter here is the run's own: opened at what `Limits` says,
    /// out of nothing. A child's will be opened out of these.
    /// A refusal here is the **launch** being refused, before anything runs. Three of them a
    /// caller can drive into:
    ///
    /// - a grant narrowed to something this launch never offered -- a file nobody passed in, a
    ///   variable the image never declared;
    /// - a capability the manifest marked required that this launch does not grant;
    /// - a capability granted that the manifest never asks for.
    ///
    /// The last two need a manifest, and an image carrying none declares nothing to violate.
    pub(crate) fn rooted(
        decls: Decls,
        granted: &Grant,
        limits: &Limits,
        digest: &str,
        manifest: Option<&Manifest>,
    ) -> wasmtime::Result<Self> {
        let cfg_decls = decls;
        let mut cfg = Config::new(cfg_decls.clone());
        let spore = declaration(digest, granted, manifest);
        let requested = with_limits(granted.clone(), limits);

        match transition::admit(&mut cfg, OPERATOR, &spore, &requested) {
            Ok(root) => Ok(Tree { cfg: Arc::new(Mutex::new(cfg)), me: root }),
            Err(r) => Err(wasmtime::Error::msg(refused(&r, &cfg_decls, &requested))),
        }
    }

    /// **`open`**: spawn a child of this run, and hand back a view of the tree that is the child.
    ///
    /// This is where `runs-spawned` is charged and `live-runs` held, where the child's own meters
    /// are opened out of this run's balances, and where a grant wider than this run holds is
    /// refused -- all of it `microbe-core`'s, none of it decided here. The child shares the
    /// configuration, so what it consumes is consumed where its parent can see it.
    pub(crate) fn open_child(
        &self,
        named: &str,
        spore: &Spore,
        requested: &Grant,
    ) -> Result<Tree, microbe_core::token::Refusal> {
        let mut cfg = self.lock();
        let child = transition::open(&mut cfg, self.me, named, spore, requested)?;
        Ok(Tree { cfg: Arc::clone(&self.cfg), me: child })
    }

    /// **`start`**: hand a live child arguments. G10 refuses a handle naming a run this one did
    /// not spawn, which is what makes the handle safe to hold without being unforgeable.
    pub(crate) fn start_child(
        &self,
        child: Handle,
        arguments: Vec<String>,
    ) -> Result<(), microbe_core::token::Refusal> {
        transition::start(&mut self.lock(), self.me, child, arguments)
    }

    /// **`join`**: take what a started child left outstanding. The host runs the guest; this is
    /// the model's half, and it is what G10 is checked at.
    pub(crate) fn join_child(
        &self,
        child: Handle,
    ) -> Result<Vec<String>, microbe_core::token::Refusal> {
        transition::join(&mut self.lock(), self.me, child)
    }

    /// **`close`**: end a child and everything below it, wherever it had got to.
    pub(crate) fn close_child(&self, child: Handle) -> Result<(), microbe_core::token::Refusal> {
        transition::close(&mut self.lock(), self.me, child)
    }

    /// Take `bytes` of the memory ceiling, or say which guard stopped it.
    ///
    /// `Err(G4)` is the ceiling reached -- the growth the guest asked for does not fit under the
    /// bound -- and is the refusal the limiter turns into a denied growth.
    pub(crate) fn take_memory(&mut self, bytes: u64) -> Result<(), Violation> {
        transition::take(&mut self.lock(), self.me, MEMORY, bytes)
    }

    /// Charge what the run consumed of a budget. An unmetered quantity moves nothing (G3), which
    /// is the case where no bound was stated.
    pub(crate) fn spend(&mut self, q: &str, amount: u64) -> Result<(), Violation> {
        transition::spend(&mut self.lock(), self.me, q, amount)
    }

    /// End the run and everything below it, releasing every holding and settling every meter.
    ///
    /// A parent's end ends its whole subtree, so a child nobody closed dies with the run that
    /// spawned it rather than outliving it.
    pub(crate) fn finish(&mut self) {
        transition::terminate(&mut self.lock(), self.me);
    }

    /// Which run this is.
    pub fn run(&self) -> Handle {
        self.me
    }

    /// The whole configuration, for a check that has to read it.
    ///
    /// A guard rather than a reference, because the tree is shared. Held for the length of one
    /// check and never across an await.
    pub fn config(&self) -> MutexGuard<'_, Config> {
        self.lock()
    }

    fn lock(&self) -> MutexGuard<'_, Config> {
        // A transition is arithmetic over maps and panics nowhere a caller can reach, so a
        // poisoned lock would be a defect in this crate rather than a state to recover from.
        self.cfg.lock().expect("a transition panicked and poisoned the run tree")
    }
}

/// The bounds `Limits` states, as a grant carries them.
///
/// `wall` is absent on purpose: elapsed real time is a **deadline**, which opens no meter and is
/// compared against a clock section 7 does not advance here. Stating it would record a point
/// nothing is ever judged against.
pub(crate) fn with_limits(grant: Grant, limits: &Limits) -> Grant {
    let mut grant = grant.with_bound(MEMORY, Amount::Finite(limits.memory as u64));
    // Silence is unbounded (D8) in each case, which leaves the run unmetered on that quantity --
    // and for fuel that is what an unmetered store already is.
    if let Some(f) = limits.fuel {
        grant = grant.with_bound(FUEL, Amount::Finite(f));
    }
    // A bound on either spawn dimension is refused where the grant does not name `spawn` (D18),
    // so a run that cannot delegate is never given a budget for delegating.
    if grant.holds_cap(SPAWN) {
        if let Some(n) = limits.spawns {
            grant = grant.with_bound(RUNS_SPAWNED, Amount::Finite(n));
        }
        if let Some(n) = limits.live_runs {
            grant = grant.with_bound(LIVE_RUNS, Amount::Finite(n));
        }
    }
    grant
}

/// Why the launch was refused, naming what a caller can act on.
///
/// `Reason::Field` is the reachable case and the only one worth spelling: the grant narrows some
/// capability's field to a value outside what this launch declares exists, and what the caller
/// wants to know is *which* value. The rest are defects in how this file built the request rather
/// than answers, so they say what they are.
fn refused(r: &Refusal, decls: &Decls, granted: &Grant) -> String {
    // A capability names one of the manifest's two declaration rules, and which one is settled by
    // the side it is missing from: granted and never asked for, or asked for and never granted.
    if let Reason::Capability(c) = &r.reason {
        return if granted.holds_cap(c) {
            format!("{c} is granted but this image never asks for it, so nothing would use it")
        } else {
            format!("{c} is required by this image, and this launch does not grant it")
        };
    }
    let Reason::Field(c, f) = &r.reason else {
        return format!(
            "this run could not be admitted ({r:?}). The grant and the declarations it was \
             checked against come from one registry, so this is a defect rather than a request \
             to change"
        );
    };
    let universe = decls.caps.get(c).and_then(|d| d.fields.get(f));
    let value = granted.restriction(c).and_then(|r| r.get(f));
    match (universe, value) {
        (Some(Universe::Names(have)), Some(Val::Names(want))) => {
            let extra: Vec<&str> = want.difference(have).map(String::as_str).collect();
            let offers = if have.is_empty() {
                "it offers none".to_string()
            } else {
                format!("it offers {}", have.iter().cloned().collect::<Vec<_>>().join(", "))
            };
            format!(
                "{} is granted on {c} but this launch does not offer it: {offers}",
                extra.join(", ")
            )
        }
        _ => format!("the grant narrows {c}'s {f} outside what this launch offers"),
    }
}

/// The spore being admitted: what the image says about itself, which is the manifest's to say.
///
/// **Without a manifest the launch is the whole declaration.** Running a bare component is a real
/// thing to do and there is nothing else to read a declaration from, so the granted set is taken
/// as declared and neither of `admit`'s declaration checks can fire -- the same rule `declared`
/// already states for environment names.
///
/// With one, both become live. A required capability nobody granted is refused, and so is a grant
/// naming a capability the manifest never asked for (D18): it could only ever wire authority into
/// a run with no code to use it.
///
/// Field minima are not read from a manifest, which has no way to spell one. `optionally_at_least`
/// is the model's and stays unreachable from an image until there is a syntax for it.
pub(crate) fn declaration(digest: &str, granted: &Grant, manifest: Option<&Manifest>) -> Spore {
    let Some(m) = manifest else {
        return granted.cap_names().fold(Spore::named(digest), |s, c| s.optionally(c));
    };
    let required: BTreeSet<String> = m.required().into_iter().collect();
    m.declared().iter().fold(Spore::named(digest), |s, c| {
        if required.contains(c) { s.requiring(c) } else { s.optionally(c) }
    })
}
