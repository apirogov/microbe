//! Section 4's catalogue: the shapes, each a bounded meet-semilattice.
//!
//! A shape is the type of one narrowable value. [`Universe`] is the shape -- it fixes which values
//! exist, the order over them, the top and the bottom -- and [`Val`] is a value in one. Keeping
//! them apart is what lets the laws be stated over a generated universe rather than a fixed one.
//!
//! **The catalogue holds only shapes something builds** (D61). Four rows stood here that no
//! capability ever constructed -- an address set, an ordered enum, a flag set and a precision --
//! and all four declared their universe in the capability's own code, which D60 forbids. Two of
//! them were also the only values that could not say what they were without their universe beside
//! them, being an index into a declared list: `2` means whatever is third today, in a grant and in
//! a record that outlive the list. A row is cheap, and comes back with the capability that needs
//! it.
//!
//! What a **field** may take is [`Universe::Names`] or [`Universe::Paths`], and D60 governs where
//! each one's contents come from: the launch, never a constant here or in a capability.
//! [`Universe::Amounts`] is the shape of a **bound**, which is metered against a balance rather
//! than narrowed against a universe anyone supplied.

use std::collections::BTreeSet;

/// A bound's value. `Unbounded` is the top of the amount shape, so "no limit" is a value a parent
/// can write rather than a gap in a grant (section 2).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Amount {
    Finite(u64),
    Unbounded,
}

/// One shape: the universe, and with it the order, the top and the bottom.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Universe {
    /// The names the launch declares or offers. Top is all of them, bottom none.
    Names(BTreeSet<String>),
    /// The subtrees of the roots the launch mounts. Top is those roots, bottom none.
    Paths(BTreeSet<String>),
    /// A quantity bound: the amounts from zero up. Top is unbounded, bottom **zero**, because a
    /// negative amount denotes nothing and keeping it out of the universe beats refusing it later.
    Amounts,
}

/// A value in some universe.
///
/// One variant has a **canonical form**, and equality here is equality of values rather than of
/// representations: `{/a, /a/b}` denotes `{/a}`. Build those through [`Val::paths`], which
/// canonicalizes. The meet already lands in canonical form, so a value built any other way can
/// fail `a & a == a` while nothing is wrong with the lattice.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Val {
    Names(BTreeSet<String>),
    Paths(BTreeSet<String>),
    Amount(Amount),
}

/// Is `p` a path a prefix set may hold: absolute, and naming only what lies under its own prefix?
///
/// [`under`] is a textual prefix test, so `/a/../b` would read as under `/a` while naming
/// something outside it -- an escape the order cannot see, because the order is the wrong place to
/// look for it. Such a path is **not a value of the shape**, which makes a grant carrying one
/// malformed and refused by name (D18) rather than a narrowing that quietly widens. A trailing
/// slash goes the same way, as a second spelling of a value that already has one.
///
/// Resolving it here instead would be a lie wherever a symbolic link is involved, since `/a/../b`
/// is then not `/b`. What resolves a path is the host, which can see the filesystem, and it does
/// so before it builds a value at all.
fn lexical(p: &str) -> bool {
    p == "/"
        || (p.starts_with('/')
            && p.split('/').skip(1).all(|s| !s.is_empty() && s != "." && s != ".."))
}

/// Is `p` at or under `q`, as path prefixes? A prefix stands for its whole subtree.
fn under(p: &str, q: &str) -> bool {
    p == q || p.starts_with(&format!("{}/", q.trim_end_matches('/')))
}

/// Drop any prefix already covered by another in the same set: `{/a, /a/b}` denotes `{/a}`.
pub(crate) fn norm_paths(ps: BTreeSet<String>) -> BTreeSet<String> {
    ps.iter().filter(|p| !ps.iter().any(|q| q != *p && under(p, q))).cloned().collect()
}

impl Val {
    /// A set of path prefixes, with any prefix already covered by another dropped.
    ///
    /// Whether each one is a path at all is [`Universe::holds`]'s to answer, not this
    /// constructor's: admission is where text a parent wrote becomes a grant, and where a refusal
    /// can name the field it came from.
    pub fn paths<I: IntoIterator<Item = String>>(ps: I) -> Val {
        Val::Paths(norm_paths(ps.into_iter().collect()))
    }

    /// Is this value in canonical form? A representation that is not denotes the same value as
    /// the one that is, and only the canonical one compares equal to a meet's output.
    pub fn is_canonical(&self) -> bool {
        match self {
            Val::Paths(p) => p.iter().all(|s| lexical(s)) && *p == norm_paths(p.clone()),
            _ => true,
        }
    }
}

impl Universe {
    pub fn top(&self) -> Val {
        match self {
            Universe::Names(u) => Val::Names(u.clone()),
            Universe::Paths(roots) => Val::Paths(norm_paths(roots.clone())),
            Universe::Amounts => Val::Amount(Amount::Unbounded),
        }
    }

    pub fn bottom(&self) -> Val {
        match self {
            Universe::Names(_) => Val::Names(BTreeSet::new()),
            Universe::Paths(_) => Val::Paths(BTreeSet::new()),
            Universe::Amounts => Val::Amount(Amount::Finite(0)),
        }
    }

    /// The widest value no wider than either side. Total: every pair has one, which is why the
    /// incubator can meet along a path without caring how the path is shaped.
    pub fn meet(&self, a: &Val, b: &Val) -> Val {
        match (a, b) {
            (Val::Names(x), Val::Names(y)) => Val::Names(x & y),
            (Val::Paths(x), Val::Paths(y)) => {
                let mut out = BTreeSet::new();
                for p in x {
                    for q in y {
                        if under(p, q) {
                            out.insert(p.clone());
                        } else if under(q, p) {
                            out.insert(q.clone());
                        }
                    }
                }
                Val::Paths(norm_paths(out))
            }
            (Val::Amount(x), Val::Amount(y)) => Val::Amount(*x.min(y)),
            // Not a lattice fact: a `Val` of the wrong variant for this universe is a malformed
            // grant, and answering it with a plausible-looking bottom would hide the bug behind a
            // legitimate result.
            (a, b) => unreachable!("shape mismatch in meet: {a:?} against {b:?}"),
        }
    }

    /// `a <= b`, read *no wider than*. Decidable, because admission decides it.
    pub fn le(&self, a: &Val, b: &Val) -> bool {
        match (a, b) {
            (Val::Names(x), Val::Names(y)) => x.is_subset(y),
            (Val::Paths(x), Val::Paths(y)) => x.iter().all(|p| y.iter().any(|q| under(p, q))),
            (Val::Amount(x), Val::Amount(y)) => x <= y,
            (a, b) => unreachable!("shape mismatch in order: {a:?} against {b:?}"),
        }
    }

    pub fn holds(&self, v: &Val) -> bool {
        let t = self.top();
        std::mem::discriminant(&t) == std::mem::discriminant(v)
            && v.is_canonical()
            && self.le(v, &t)
    }
}
