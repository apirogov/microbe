//! Section 4's grant: one partial map over a disjoint union of names (D25).
//!
//! There is one meet, taken over the **union** of names, with every hole first filled by a default
//! the *name* declares: bottom for a capability, top for a bound. The two defaults are one
//! principle, that silence never widens.
//!
//! Intersection of capability names is a **theorem** here, not a rule: nothing below intersects
//! anything, and it falls out because bottom annihilates the meet, so the entry is never inserted.
//! `tests/algebra.rs` asserts it rather than this module implementing it.
//!
//! Every function here takes a grant **well formed against the declarations**: each field's value
//! is of that field's declared shape. [`Grant::malformed_field`] decides it, and `admit` refuses a
//! request that fails it, so nothing downstream has to carry the case.

use crate::quantity::{CORE, Kind};
use crate::shape::{Amount, Universe, Val};
use crate::token::Reason;
use std::collections::{BTreeMap, BTreeSet};

pub type CapName = String;
pub type QuantName = String;
pub type FieldName = String;

/// What a capability declares. A quantity name is qualified by the capability that declares it and
/// not by its version, so `spends` keys are already qualified (section 6).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CapDecl {
    pub fields: BTreeMap<FieldName, Universe>,
    pub spends: BTreeMap<QuantName, Kind>,
}

/// Every capability the incubator knows, and every quantity's kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decls {
    pub caps: BTreeMap<CapName, CapDecl>,
    pub quants: BTreeMap<QuantName, Kind>,
}

impl Decls {
    /// The closure section 6 states, as a constructibility rule rather than a refusal.
    ///
    /// A capability declares **budget and ceiling dimensions only**: the deadline kind belongs to
    /// elapsed real time, of which a run has one, so a capability-declared deadline names a thing
    /// the model has no meaning for. And the three core quantities are what a run consumes by
    /// **existing**, belonging to no capability (D23), so a declared dimension may not take one of
    /// their names -- a capability that shadowed `fuel` would make `declarer` name it, and D18's
    /// drop-with-the-capability rule would then try to drop a quantity nothing may drop.
    ///
    /// Neither is a narrower set of declarations nor a wider one. It is not a set of declarations,
    /// so this reports rather than refuses, and the caller treats it as D18 treats any type error.
    pub fn malformed(&self) -> Option<String> {
        for (c, d) in &self.caps {
            for (q, kind) in &d.spends {
                if *kind == Kind::Deadline {
                    return Some(format!("capability {c} declares {q} as a deadline (section 6)"));
                }
                if CORE.contains(&q.as_str()) {
                    return Some(format!("capability {c} declares {q}, a core quantity (D23)"));
                }
            }
        }
        None
    }

    pub fn kind(&self, q: &str) -> Option<Kind> {
        self.quants.get(q).copied()
    }

    /// Which capability declares `q`, if any. The three core quantities are unqualified and
    /// belong to no capability, so they answer `None` and are never dropped (D18).
    ///
    /// A spend dimension's name is qualified by the capability that declares it (section 6), so at
    /// most one can claim it. That is asserted rather than assumed: two capabilities sharing a
    /// name would make this answer arbitrary, and a bound would then be judged against the
    /// wrong capability with nothing to show for it.
    pub fn declarer(&self, q: &str) -> Option<&CapName> {
        let mut found = self.caps.iter().filter(|(_, d)| d.spends.contains_key(q));
        let first = found.next().map(|(c, _)| c);
        debug_assert!(found.next().is_none(), "two capabilities declare the spend dimension {q}");
        first
    }

    /// The universe of one narrowing field, for the fill rule inside a restriction. `None` where
    /// the capability does not declare the field, which is the case a demand on it is refused in.
    pub fn field(&self, c: &str, f: &str) -> Option<&Universe> {
        self.caps.get(c)?.fields.get(f)
    }

    fn field_names(&self, c: &str) -> BTreeSet<FieldName> {
        self.caps.get(c).map(|d| d.fields.keys().cloned().collect()).unwrap_or_default()
    }
}

/// The narrowing data for one capability: a record of shaped fields.
///
/// Its **fresh bottom** -- not granted -- is absence from a grant's capability map, not a value in
/// this type. That is what keeps *granted with nothing narrowed* (present, empty record) apart
/// from *not granted* (absent), which section 4 lifts an `Option` to achieve and which a map gives
/// for free.
pub type Restriction = BTreeMap<FieldName, Val>;

/// A grant is a partial map over a **disjoint union** of names (D25), rendered as the two maps the
/// union actually has. The pairing of a name with the kind of value it takes is then held by the
/// type rather than by convention, which is what D3 asks of the narrowing algebra: a capability
/// name cannot carry a bound, and a quantity name cannot carry a restriction, because there is
/// nowhere to put them.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Grant {
    caps: BTreeMap<CapName, Restriction>,
    bounds: BTreeMap<QuantName, Amount>,
}

impl Grant {
    pub fn new() -> Self {
        Grant::default()
    }

    pub fn with_cap(mut self, c: &str, r: Restriction) -> Self {
        self.caps.insert(c.into(), r);
        self
    }

    /// Grant a capability with nothing narrowed: present with an empty record, which is not the
    /// same value as absent.
    pub fn with_bare_cap(self, c: &str) -> Self {
        self.with_cap(c, Restriction::new())
    }

    pub fn with_bound(mut self, q: &str, a: Amount) -> Self {
        self.bounds.insert(q.into(), a);
        self
    }

    pub fn holds_cap(&self, c: &str) -> bool {
        self.caps.contains_key(c)
    }

    pub fn restriction(&self, c: &str) -> Option<&Restriction> {
        self.caps.get(c)
    }

    pub fn cap_names(&self) -> impl Iterator<Item = &CapName> {
        self.caps.keys()
    }

    pub fn bound_names(&self) -> impl Iterator<Item = &QuantName> {
        self.bounds.keys()
    }

    /// Does this grant *state* a bound on `q`? Silence is not a bound, and only a stated bound is
    /// compared, reserved and metered (D24).
    pub fn states(&self, q: &str) -> Option<Amount> {
        self.bounds.get(q).copied()
    }

    /// Drop every entry equal to its own default: a bound at `unbounded`, and a **narrowing field
    /// at its own top**. Both are absence written out.
    ///
    /// The field half is what makes the meet idempotent. A grant may be written with a field
    /// explicitly at top -- a perfectly legal value -- and the meet drops it from its output, so
    /// without canonicalizing the input `a & a != a` while every accessor still answers the same:
    /// an idempotence that holds only as long as nobody compares two grants.
    pub fn normalize(mut self, d: &Decls) -> Self {
        self.bounds.retain(|_, a| *a != Amount::Unbounded);
        for (c, r) in self.caps.iter_mut() {
            r.retain(|f, v| d.field(c, f).is_none_or(|u| *v != u.top()));
        }
        self
    }

    /// One meet, over the **union** of names, with every hole filled by the default its name
    /// declares: bottom for a capability, top for a bound.
    ///
    /// **Intersection of capability names is a theorem, not a rule.** Nothing below intersects
    /// anything: a capability absent from either side fills with bottom and bottom annihilates the
    /// meet, so the entry is never inserted -- which is exactly intersection.
    pub fn meet(&self, other: &Grant, d: &Decls) -> Grant {
        let mut caps = BTreeMap::new();
        for (c, mine) in &self.caps {
            let Some(theirs) = other.caps.get(c) else { continue }; // filled with bottom, annihilates
            let mut out = Restriction::new();
            for f in d.field_names(c) {
                let Some(u) = d.field(c, &f) else { continue };
                let x = mine.get(&f).cloned().unwrap_or_else(|| u.top());
                let y = theirs.get(&f).cloned().unwrap_or_else(|| u.top());
                out.insert(f, u.meet(&x, &y));
            }
            caps.insert(c.clone(), out);
        }
        let names: BTreeSet<&QuantName> = self.bounds.keys().chain(other.bounds.keys()).collect();
        let bounds = names
            .into_iter()
            .map(|q| {
                let a = self.states(q).unwrap_or(Amount::Unbounded); // top fills a hole
                let b = other.states(q).unwrap_or(Amount::Unbounded);
                (q.clone(), a.min(b))
            })
            .collect();
        Grant { caps, bounds }.normalize(d)
    }

    /// Section 2's order, on the capability half: name inclusion and fieldwise narrowing.
    ///
    /// Taken over what this grant **states**. A capability it is silent on is bottom and below
    /// anything, so silence never makes the comparison fail. The bound half of the order is not
    /// here: a stated bound is compared against the parent's *binding* bound, which `admit` does.
    pub fn caps_le(&self, other: &Grant, d: &Decls) -> bool {
        self.caps.iter().all(|(c, mine)| match other.restriction(c) {
            None => false, // they do not hold it at all
            Some(theirs) => d.field_names(c).iter().all(|f| {
                let u = d.field(c, f).expect("f came from this capability's own field names");
                let a = mine.get(f).cloned().unwrap_or_else(|| u.top());
                let b = theirs.get(f).cloned().unwrap_or_else(|| u.top());
                u.le(&a, &b)
            }),
        })
    }

    /// The first bound naming a capability this grant never mentions, if any.
    ///
    /// Distinct from D18's drop, and the distinction is the parent's intent. A bound on a
    /// capability the grant *names* and R7 then drops goes quietly with it: the parent offered
    /// something the code cannot request, which is harmless. A bound on a capability the grant
    /// never names at all is a mistake -- nobody means to bound a dimension of something they are
    /// not handing over -- so it is refused, and the parent deletes the useless bound rather than
    /// never learning it did nothing.
    pub fn bound_without_capability(&self, d: &Decls) -> Option<QuantName> {
        self.bounds.iter().find_map(|(q, _)| match d.declarer(q) {
            Some(c) if !self.caps.contains_key(c) => Some(q.clone()),
            _ => None,
        })
    }

    /// The first field whose value is not of its declared shape, if any.
    ///
    /// A grant is written by a parent, and one pairing a field with a value of the wrong shape is
    /// malformed in the way a call carrying a ceiling figure is malformed: not a narrower grant,
    /// not a wider one, but not a grant. The type cannot rule it out -- a `Restriction` is a map of
    /// names to values and the shapes live in the declarations -- so admission decides it and
    /// refuses, and everything downstream may then assume it away.
    pub fn malformed_field(&self, d: &Decls) -> Option<(CapName, FieldName)> {
        self.caps.iter().find_map(|(c, r)| {
            r.iter().find_map(|(f, v)| match d.field(c, f) {
                Some(u) if u.holds(v) => None,
                _ => Some((c.clone(), f.clone())),
            })
        })
    }

    /// The first capability name this grant carries that the manifest never declared, if any.
    ///
    /// Handing over what the code cannot request is a caller's mistake and is refused, not taken
    /// quietly (D18): a name taken quietly would open a meter for a quantity the run can never
    /// move, and a bound stated on it would hold a delegation out of the parent for the child's
    /// whole lifetime in favour of nothing. The three core quantities are unqualified and belong
    /// to no capability, so no manifest declares them and this never reaches them.
    pub fn cap_not_declared(&self, declared: &BTreeSet<CapName>) -> Option<CapName> {
        self.caps.keys().find(|c| !declared.contains(*c)).cloned()
    }
}

/// One callable entry, with what it demands of each narrowing field.
#[derive(Clone, Debug)]
pub struct Operation {
    pub cap: CapName,
    pub name: String,
    pub demands: BTreeMap<FieldName, Val>,
}

/// R6. The conjunction, over the capability's fields, of `demand(op, f) <= restriction(f)`, in
/// that field's own shape order.
///
/// No other form: no cross-field logic, no negation, no predicate of the capability's devising.
/// Monotonicity is then a consequence rather than an obligation, which `tests/algebra.rs` asserts.
///
/// `Ok` is the conjunction holding. **The error carries which conjunct failed**, because section
/// 5 requires a refusal to name the field whose demand did not fit, and a caller handed a bare
/// `false` has to compare every field again to find out -- which is this function written twice.
pub fn permits(d: &Decls, r: Option<&Restriction>, op: &Operation) -> Result<(), Reason> {
    // Bottom permits nothing, and names the capability rather than a field: there is no
    // restriction to have failed against.
    let Some(r) = r else { return Err(Reason::Capability(op.cap.clone())) };
    for (f, demand) in &op.demands {
        // A demand naming a field the capability does not declare is refused: there is no
        // universe to compare it against, and a grant cannot narrow what nothing declares, so
        // permitting it would be authority nobody could have withheld. Closed, like bottom above.
        let fits = match d.field(&op.cap, f) {
            None => false,
            Some(u) => u.le(demand, &r.get(f).cloned().unwrap_or_else(|| u.top())), // absent is top
        };
        if !fits {
            return Err(Reason::Field(op.cap.clone(), f.clone()));
        }
    }
    Ok(())
}

/// `binding(r, q) = meet over a in root..r of fill(G_a, q)`.
///
/// Top is the identity of meet, so every silent ancestor drops out and the tightest bound anywhere
/// above binds; over an empty path the meet is top, which is why absence-as-top is forced.
pub fn binding_bound(path_root_first: &[&Grant], q: &str) -> Amount {
    path_root_first
        .iter()
        .map(|g| g.states(q).unwrap_or(Amount::Unbounded))
        .fold(Amount::Unbounded, Ord::min)
}
