//! Section 7's configuration: what the incubator holds at one instant.

use crate::grant::{CapName, Decls, Grant, QuantName};
use crate::quantity::{ELAPSED, Kind, SPAWN};
use crate::shape::Amount;
use std::collections::{BTreeMap, BTreeSet};

pub type RunId = usize;
pub type SporeId = String;
/// Whatever a call carries in and a run hands back. The model cares about when values move, not
/// what they are.
pub type Values = Vec<String>;

/// **A handle to a live run**, which `open` returns and `start`, `join` and `close` take.
///
/// It is the run's own id, and that is not a weakness: the incubator answers a handle only to the run
/// that spawned the target, so forging one buys nothing -- a forged handle names a run whose
/// parent the forger is not, and is `denied`. Non-transferability therefore does the work that
/// unforgeability would otherwise have to (D31), and the handle confers nothing: it names a grant
/// edge its holder already has.
pub type Handle = RunId;

/// The operator sits at the root of the grant graph. It is not a run, and its grant is the top --
/// but it is a metered principal like any parent (D27), so a root's meter can open out of its own.
pub const OPERATOR: RunId = 0;

/// A meter exists for one **principal** -- a run, or the operator -- and one **reservable**
/// quantity, exactly where that principal's grant states a bound on it.
///
/// `balance + held + in use = the bound the meter was opened at` is T2, and every field below is
/// moved only in ways that preserve it.
#[derive(Clone, Debug, PartialEq)]
pub struct Meter {
    pub bound: u64,
    pub balance: u64,
    pub held: u64,
    /// For a **budget**, cumulative: what the meter's drawers have spent while they lived, with
    /// what every sub-meter opened out of it settled back on terminating -- a total no
    /// configuration keeps, which is why it accrues here. For a **ceiling**, the sum of the
    /// holdings **taken against it**, every holding being against its holder's applicable meter
    /// (section 7).
    pub in_use: u64,
    /// The parent's meter this one's delegation hold was taken out of, where one was. `None`
    /// where the parent had no meter for the quantity -- the operator, or a silent parent with
    /// no metered ancestor -- and then nothing above it is settled into.
    pub opened_out_of: Option<RunId>,
}

impl Meter {
    fn open(bound: u64, opened_out_of: Option<RunId>) -> Self {
        Meter { bound, balance: bound, held: 0, in_use: 0, opened_out_of }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub grant: Grant,
    pub parent: RunId,
    pub spore: SporeId,
    /// The work outstanding on this run: `Some` between `start` and `join`, `None` otherwise.
    /// Arguments arrive at `start` and nowhere else (section 7); there is no separate inbound
    /// channel for them, and the values sit here because the mock's guest hands back what it was
    /// started with.
    ///
    /// **This is the mock's own, not section 7's configuration**, which carries no such term --
    /// so `state_eq` normalizes it away and no transition is guarded on it. A `start` against a
    /// run already working overwrites, and a `join` where nothing was started answers with
    /// nothing. Whether the model wants an answer for either turns on what marks a run finished,
    /// which is section 11's.
    pub outstanding: Option<Values>,

    pub meters: BTreeMap<QuantName, Meter>,
    /// Per ceiling quantity: what this run currently holds of it, and **which meter that was
    /// taken against**, which is its applicable meter for that quantity (section 7).
    pub holdings: BTreeMap<QuantName, Vec<(u64, RunId)>>,
    /// The point this run's deadline resolved to at admission.
    pub deadline: Option<u64>,
}

/// One spend, as the harness records it. **This is not part of the configuration section 7
/// defines** -- no incubator holds it -- and it is carried here only because a budget's `in use` has
/// nothing else to be checked against once a sub-meter has terminated and folded into a scalar.
/// What it buys T3 is stated there, and it is less than it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Spent {
    pub quantity: QuantName,
    pub amount: u64,
    /// The meter this spend currently lands in. `terminate` re-attributes it upward exactly as it
    /// moves the meter's own `in_use`, so a disagreement between the two is a real defect.
    pub at: RunId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// What each installed capability declares, and -- by its key set -- **which capabilities are
    /// installed**. Section 7 makes these one fact: the configuration holds the installed set and
    /// what *each installed capability* declares, so a declaration without an implementation names
    /// nothing and an implementation without a declaration has no surface to call. They were two
    /// fields and could disagree; building the operator's top from the keys then passed the whole
    /// suite, which is what a second source for one fact buys.
    ///
    /// Fixed at construction and moved by no transition (D44). Whether the incubator answers a
    /// capability itself or dispatches to a plugin is the implementation's to arrange and no
    /// configuration records it (D37).
    pub decls: Decls,
    /// The bounds the operator holds itself to, and the meters they open. The operator is metered
    /// like any parent: a cap on what it admits across everything is a bound it states, drawn on
    /// by every root run, rather than a second kind of limit no grant can name. Where it states
    /// none, nothing above a root is bounded, which is D8's normal case.
    operator_bounds: BTreeMap<QuantName, Amount>,
    /// The operator's **point**, where it states one: an absolute instant, not a duration, since
    /// the operator has no admission of its own to resolve one against. It composes downward by
    /// the meet like any other bound -- a run it admits may state an earlier point and never a
    /// later one, at any depth (T7).
    pub operator_point: Option<u64>,
    operator_meters: BTreeMap<QuantName, Meter>,
    pub runs: BTreeMap<RunId, Run>,
    /// The current instant, which `admit` reads to resolve a stated duration to a point. An
    /// ambient input rather than state an incubator holds: section 7 lists no clock and no transition
    /// that advances one, and `tick` is the harness moving it.
    pub now: u64,
    pub journal: Vec<Spent>,
    /// How a fresh run gets its name. An ambient counter rather than state an incubator holds:
    /// section 7's configuration lists no such thing, exactly as it lists no clock.
    next_run: RunId,
}

impl Config {
    /// Panics on declarations section 6 forecloses (D23): a set that states them is not a narrower
    /// incubator but no incubator at all, so there is nothing for a configuration to be built from. Not D18,
    /// which rules on a value an asker supplies against a shape already declared, and so has an
    /// asker to hear the refusal; a declaration contradicting section 6's closure has none.
    pub fn new(decls: Decls) -> Self {
        if let Some(why) = decls.malformed() {
            panic!("declarations section 6 forecloses: {why}");
        }
        assert!(
            decls.caps.contains_key(SPAWN),
            "spawn is in every installed set: no run could delegate without it (section 7)"
        );
        Config {
            decls,
            operator_bounds: BTreeMap::new(),
            operator_point: None,
            operator_meters: BTreeMap::new(),
            runs: BTreeMap::new(),
            now: 0,
            journal: Vec::new(),
            next_run: OPERATOR + 1,
        }
    }

    /// Which capabilities this incubator answers: the capabilities it has declarations for, since
    /// section 7 makes those one fact and not two.
    pub fn installed(&self) -> BTreeSet<CapName> {
        self.decls.caps.keys().cloned().collect()
    }

    /// May `who` use a handle to `target`? Only the parent that spawned it (G10); what that buys
    /// is `Handle`'s own documentation.
    pub fn may_use(&self, who: RunId, target: Handle) -> bool {
        self.runs.get(&target).is_some_and(|r| r.parent == who)
    }

    /// Equality as **section 7 defines a configuration**: everything the model lists, and nothing
    /// this crate carries that the model does not.
    ///
    /// Four things are normalized away, each documented above as outside section 7's
    /// configuration: the two **id minters**, the **journal**, the **clock** and a run's
    /// **outstanding** work. The minters matter
    /// most to get right -- a refused `open` really did make a call, so the call name it spent is
    /// spent, and that is not "the state moving" in the sense section 7 claims nothing does.
    ///
    /// A run's **outstanding** work goes with them, for the same reason: section 7's configuration
    /// has no such term. A transition is a function of the configuration, so a term the
    /// configuration does not carry is a term nothing can be guarded on -- which is why neither
    /// `start` nor `join` is.
    ///
    /// Built by normalizing on clones rather than by listing the fields that matter, so a field
    /// added later is compared whether or not anyone remembers this method.
    pub fn state_eq(&self, other: &Config) -> bool {
        let strip = |c: &Config| {
            let mut c = c.clone();
            c.next_run = 0;
            c.now = 0;
            c.journal.clear();
            for r in c.runs.values_mut() {
                r.outstanding = None;
            }
            c
        };
        strip(self) == strip(other)
    }

    pub(crate) fn fresh_run(&mut self) -> RunId {
        let id = self.next_run;
        self.next_run += 1;
        id
    }

    pub(crate) fn open_meter(&mut self, run: RunId, q: &str, bound: u64, out_of: Option<RunId>) {
        if let Some(r) = self.runs.get_mut(&run) {
            r.meters.insert(q.into(), Meter::open(bound, out_of));
        }
    }

    /// **No absolute top, but a top per installed set.** There is no widest map without a fixed
    /// universe of names, and the installed set is that universe, fixed for an incubator's whole
    /// life (D44); relative to it the top is every installed name at top, every bound unbounded,
    /// and that is what the operator holds. Derived rather than stored, so a name with nothing
    /// installed is outside it by construction -- which is why a root admission answers `denied`
    /// and never `unavailable`.
    pub fn operator_grant(&self) -> Grant {
        let caps = self.installed().iter().fold(Grant::new(), |g, c| g.with_bare_cap(c));
        self.operator_bounds.iter().fold(caps, |g, (q, a)| g.with_bound(q, *a))
    }

    /// Bound the operator itself. Its capability half stays the top relative to the installed set
    /// -- that is what makes a name with nothing installed `denied` at a root -- while its bound
    /// half is ordinary, and unbounded where it says nothing.
    /// # Panics
    ///
    /// Where any run is live or any call is in flight. The operator's bounds and meters belong to
    /// an **initial configuration** (section 7) and no transition opens one, so replacing a meter
    /// later would discard delegation holds taken against it and break T2 and T3 from outside the
    /// transition system entirely.
    pub fn bound_operator(&mut self, q: &str, bound: u64) {
        assert!(
            self.runs.is_empty(),
            "the operator's bounds are an initial configuration's: no runs"
        );
        // Elapsed real time is the one bound stated as a point rather than a duration, the operator
        // having no admission to resolve one against. It opens no meter -- a point is not a
        // quantity anyone runs out of -- and reaches the whole tree by the meet, not by a rule of
        // its own.
        if q == ELAPSED {
            self.operator_point = Some(bound);
            return;
        }
        self.operator_bounds.insert(q.into(), Amount::Finite(bound));
        if self.decls.kind(q).is_some_and(Kind::reservable) {
            self.operator_meters.insert(q.into(), Meter::open(bound, None));
        }
    }

    /// Every meter in the configuration with the principal holding it, the operator included.
    pub fn all_meters(&self) -> impl Iterator<Item = (RunId, &QuantName, &Meter)> {
        self.operator_meters
            .iter()
            .map(|(q, m)| (OPERATOR, q, m))
            .chain(self.runs.iter().flat_map(|(r, run)| run.meters.iter().map(|(q, m)| (*r, q, m))))
    }

    /// The grant a party holds. The operator is not a run and has its own.
    /// The point a child of `parent` inherits where its own grant states none.
    ///
    /// A root's parent is the operator, which is no key of `runs` and carries its point
    /// separately, so both the admission comparison and the recorded point must read it here.
    pub fn parent_point(&self, parent: RunId) -> Option<u64> {
        self.runs.get(&parent).map_or(self.operator_point, |r| r.deadline)
    }

    pub fn grant_of(&self, who: RunId) -> Grant {
        if who == OPERATOR { self.operator_grant() } else { self.runs[&who].grant.clone() }
    }

    /// Root first, for the meet that gives a binding bound.
    pub fn path(&self, run: RunId) -> Vec<RunId> {
        let mut out = Vec::new();
        let mut cur = run;
        while cur != OPERATOR {
            out.push(cur);
            let Some(r) = self.runs.get(&cur) else { break };
            cur = r.parent;
        }
        out.push(OPERATOR);
        out.reverse();
        out
    }

    /// The nearest meter for `q` at or above `run`: its own where its grant states a bound, and
    /// otherwise the nearest ancestor's. **A run may have none** -- D8 makes an omitted bound the
    /// normal case -- and such a run is *unmetered* on `q`.
    pub fn applicable(&self, run: RunId, q: &str) -> Option<RunId> {
        let mut cur = run;
        while cur != OPERATOR {
            let r = self.runs.get(&cur)?;
            if r.meters.contains_key(q) {
                return Some(cur);
            }
            cur = r.parent;
        }
        // The operator is the last place to look, not a place with nothing in it.
        self.operator_meters.contains_key(q).then_some(OPERATOR)
    }

    pub fn meter(&self, owner: RunId, q: &str) -> Option<&Meter> {
        if owner == OPERATOR {
            return self.operator_meters.get(q);
        }
        self.runs.get(&owner)?.meters.get(q)
    }

    pub(crate) fn meter_mut(&mut self, owner: RunId, q: &str) -> Option<&mut Meter> {
        if owner == OPERATOR {
            return self.operator_meters.get_mut(q);
        }
        self.runs.get_mut(&owner)?.meters.get_mut(q)
    }

    /// Every run at or below `run`, deepest first -- the order `terminate` step 3 needs, so that a
    /// nested descendant settles into its parent before that parent settles into its own.
    pub fn subtree_deepest_first(&self, run: RunId) -> Vec<RunId> {
        let mut depth: Vec<(usize, RunId)> = Vec::new();
        for &id in self.runs.keys() {
            let p = self.path(id);
            if p.contains(&run) {
                depth.push((p.len(), id));
            }
        }
        depth.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        depth.into_iter().map(|(_, id)| id).collect()
    }

    /// Elapsed real time has no meter: its balance is the time to the run's resolved point, which
    /// falls with the clock and against which nothing is held or charged.
    pub fn past_deadline(&self, run: RunId) -> bool {
        self.runs.get(&run).and_then(|r| r.deadline).is_some_and(|p| self.now > p)
    }

    pub(crate) fn is_reservable(&self, q: &str) -> bool {
        self.decls.kind(q).is_some_and(Kind::reservable)
    }
}
