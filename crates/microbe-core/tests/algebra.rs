//! Section 4's laws. A shape is a bounded meet-semilattice, and these are the properties the
//! section gives as the *reason* the incubator can meet along a path without caring how it is shaped.

use microbe_core::grant::{CapDecl, Decls, Grant, Operation, Restriction, binding_bound, permits};
use microbe_core::quantity::Kind;
use microbe_core::shape::{Amount, Universe, Val};
use microbe_core::token::Reason;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// One universe and three values in it, so the laws can be stated over a generated shape rather
/// than a fixed one.
fn shape_and_vals() -> impl Strategy<Value = (Universe, Val, Val, Val)> {
    let names = prop::collection::btree_set("[a-c]", 0..4).prop_flat_map(|u: BTreeSet<String>| {
        let uu = u.clone();
        let sub = || {
            let u = uu.clone();
            prop::collection::vec(any::<bool>(), u.len()).prop_map(move |m| {
                Val::Names(u.iter().zip(&m).filter(|(_, k)| **k).map(|(n, _)| n.clone()).collect())
            })
        };
        (Just(Universe::Names(u)), sub(), sub(), sub())
    });
    let paths = {
        const OPTS: [&str; 4] = ["/", "/a", "/a/b", "/c"];
        let pick = prop::collection::btree_set(prop::sample::select(&OPTS[..]), 0..3)
            .prop_map(|s| Val::paths(s.into_iter().map(String::from)));
        let u = Universe::Paths(BTreeSet::from(["/".to_string()]));
        (Just(u), pick.clone(), pick.clone(), pick)
    };
    // A universe of **several roots, none of them the filesystem root**, which is what a path
    // field's universe is once it comes from the mounts a launch has (D60). The laws have to hold
    // over it for the same reason they are stated over a generated universe at all: the one the
    // rows above happen to use is not the one a capability will declare.
    let mounts = {
        const OPTS: [&str; 4] = ["/a", "/a/b", "/c", "/c/d"];
        let pick = prop::collection::btree_set(prop::sample::select(&OPTS[..]), 0..3)
            .prop_map(|s| Val::paths(s.into_iter().map(String::from)));
        let u = Universe::Paths(BTreeSet::from(["/a".to_string(), "/c".to_string()]));
        (Just(u), pick.clone(), pick.clone(), pick)
    };
    let scal = {
        let a = prop::option::of(0u64..50)
            .prop_map(|o| Val::Amount(o.map_or(Amount::Unbounded, Amount::Finite)));
        (Just(Universe::Amounts), a.clone(), a.clone(), a)
    };
    prop_oneof![names, paths, mounts, scal]
}

/// A path that escapes its own prefix is **not a value of the shape**, so a grant carrying one is
/// malformed and refused by name rather than compared.
///
/// `under` is a textual prefix test: `/a/../b` reads as under `/a` while naming something outside
/// it. The order cannot see that and is not asked to -- the universe does not contain the value.
#[test]
fn a_path_that_escapes_its_prefix_is_not_in_the_universe() {
    let u = Universe::Paths(BTreeSet::from(["/a".to_string()]));
    let escape = Val::Paths(BTreeSet::from(["/a/../b".to_string()]));
    assert!(u.le(&escape, &u.top()), "it is textually under /a, which is the whole problem");
    assert!(!escape.is_canonical(), "and it is not a path this shape has");
    assert!(!u.holds(&escape), "so the universe does not hold it");

    for bad in ["a/b", "/a/./b", "/a/", "/a//b"] {
        let v = Val::Paths(BTreeSet::from([bad.to_string()]));
        assert!(!u.holds(&v), "{bad} is not a value of the path shape");
    }
    for good in ["/a", "/a/b", "/"] {
        let v = Val::Paths(BTreeSet::from([good.to_string()]));
        assert!(v.is_canonical(), "{good} is a path");
    }
}

proptest! {
    /// Meet is idempotent, commutative and associative, and **total** -- every pair has one.
    #[test]
    fn meet_is_a_semilattice((u, a, b, c) in shape_and_vals()) {
        prop_assert_eq!(u.meet(&a, &a), a.clone(), "idempotent");
        prop_assert_eq!(u.meet(&a, &b), u.meet(&b, &a), "commutative");
        prop_assert_eq!(u.meet(&u.meet(&a, &b), &c), u.meet(&a, &u.meet(&b, &c)), "associative");
    }

    /// Top is the identity of meet -- which is why every silent ancestor drops out of a binding
    /// bound -- and bottom is the annihilator, which is why one silent ancestor closes a
    /// capability for a whole subtree.
    #[test]
    fn top_is_identity_and_bottom_annihilates((u, a, _b, _c) in shape_and_vals()) {
        prop_assert_eq!(u.meet(&a, &u.top()), a.clone(), "top is the identity");
        prop_assert_eq!(u.meet(&a, &u.bottom()), u.bottom(), "bottom annihilates");
    }

    /// The meet is the greatest lower bound, so it is below both sides and the order agrees.
    #[test]
    fn meet_agrees_with_the_order((u, a, b, _c) in shape_and_vals()) {
        let m = u.meet(&a, &b);
        prop_assert!(u.le(&m, &a) && u.le(&m, &b), "meet is below both sides");
        prop_assert_eq!(u.le(&a, &b), u.meet(&a, &b) == a, "a <= b iff a & b == a");
    }

    /// Every value sits between bottom and top, is canonical, and is in its universe.
    #[test]
    fn bounded((u, a, _b, _c) in shape_and_vals()) {
        prop_assert!(u.le(&u.bottom(), &a) && u.le(&a, &u.top()));
        prop_assert!(u.holds(&a), "a generated value must be in its universe");
        prop_assert!(u.meet(&a, &a).is_canonical(), "the meet lands in canonical form");
    }
}

// --- the grant map, D25 -----------------------------------------------------------------------

fn decls() -> Decls {
    let mut caps = BTreeMap::new();
    caps.insert(
        "fs".to_string(),
        CapDecl {
            fields: BTreeMap::from([(
                "mount".to_string(),
                Universe::Paths(BTreeSet::from(["/".to_string()])),
            )]),
            spends: BTreeMap::new(),
        },
    );
    caps.insert("chat".to_string(), CapDecl::default());
    Decls { caps, quants: BTreeMap::from([("tokens".to_string(), Kind::Budget)]) }
}

fn mount(p: &str) -> BTreeMap<String, Val> {
    BTreeMap::from([("mount".to_string(), Val::Paths(BTreeSet::from([p.to_string()])))])
}

/// **Intersection of capability names is a theorem, not a rule.** Nothing in `grant.rs`
/// intersects anything: bottom annihilates the meet and normalize then drops the entry.
#[test]
fn intersection_of_names_falls_out_of_the_meet() {
    let d = decls();
    let a = Grant::new().with_cap("fs", mount("/data")).with_bare_cap("chat");
    let b = Grant::new().with_cap("fs", mount("/data/x"));
    let m = a.meet(&b, &d);
    assert!(m.holds_cap("fs"), "in both, so kept");
    assert!(!m.holds_cap("chat"), "in one only, so dropped -- which is intersection");
    assert_eq!(
        m.restriction("fs").unwrap()["mount"],
        Val::Paths(BTreeSet::from(["/data/x".to_string()]))
    );
}

/// The other half of D25, and the half stating intersection as a *rule* would break: a parent
/// silent on a quantity must not let a child hold more than the path allows.
#[test]
fn silence_never_widens_on_either_half() {
    let d = decls();
    let outer = Grant::new().with_bound("tokens", Amount::Finite(100));
    let middle = Grant::new(); // says nothing about tokens
    let child = Grant::new().with_bound("tokens", Amount::Finite(1000));

    let met = outer.meet(&middle, &d).meet(&child, &d);
    assert_eq!(
        met.states("tokens"),
        Some(Amount::Finite(100)),
        "the outer cap binds through silence"
    );

    let path = [&outer, &middle, &child];
    assert_eq!(binding_bound(&path, "tokens"), Amount::Finite(100));
    assert_eq!(binding_bound(&[], "tokens"), Amount::Unbounded, "the empty meet is top");
}

/// A capability declaring no narrowing fields still has somewhere to be *not granted*: the fresh
/// bottom is not the empty record.
#[test]
fn a_bare_capability_can_still_be_ungranted() {
    let d = decls();
    let granted = Grant::new().with_bare_cap("chat");
    let not = Grant::new();
    assert!(granted.holds_cap("chat"));
    assert!(!not.holds_cap("chat"));
    assert_ne!(granted, not.clone());
    assert!(!granted.meet(&not, &d).holds_cap("chat"), "one silent side closes it");
}

/// Normalizing drops every entry equal to its own default. A capability's default is bottom, which
/// is absence -- there is no value to drop -- so only a bound can be normalized away.
///
/// A grant pairing a capability name with a bound, or a quantity name with a restriction, is not
/// merely forbidden here: the two-map rendering of the disjoint union leaves nowhere to write one.
#[test]
fn normalize_is_idempotent_and_the_meet_lands_in_it() {
    let d = decls();
    let g = Grant::new().with_bound("tokens", Amount::Unbounded).with_bare_cap("chat");
    let n = g.clone().normalize(&d);
    assert_eq!(n.states("tokens"), None, "an explicit unbounded is its own default");
    assert!(n.holds_cap("chat"), "a granted capability is not a default and stays");
    assert_eq!(n.clone().normalize(&d), n);
    let m = g.meet(&Grant::new().with_bare_cap("chat"), &d);
    assert_eq!(m.clone().normalize(&d), m, "the meet already normalizes");
}

// --- R6 -----------------------------------------------------------------------------------

const MOUNTS: [&str; 3] = ["/", "/data", "/data/x"];
const DEMANDS: [&str; 4] = ["/", "/data", "/data/x", "/other"];

fn read_under(p: &str) -> Operation {
    Operation {
        cap: "fs".into(),
        name: "read".into(),
        demands: BTreeMap::from([(
            "mount".to_string(),
            Val::Paths(BTreeSet::from([p.to_string()])),
        )]),
    }
}

proptest! {
    /// **Monotonicity is a consequence of the demand-fits form, not an obligation.** If `r <= r'`
    /// fieldwise and every demand fits `r`, every demand fits `r'`.
    #[test]
    fn permits_is_monotone(a in prop::sample::select(&MOUNTS[..]),
                           b in prop::sample::select(&MOUNTS[..]),
                           op in prop::sample::select(&DEMANDS[..])) {
        let d = decls();
        let (u, r, rp) = (Universe::Paths(BTreeSet::from(["/".to_string()])), mount(a), mount(b));
        let narrower = u.le(&Val::Paths(BTreeSet::from([a.to_string()])), &Val::Paths(BTreeSet::from([b.to_string()])));
        if narrower && permits(&d, Some(&r), &read_under(op)).is_ok() {
            prop_assert!(permits(&d, Some(&rp), &read_under(op)).is_ok(), "narrowing a field cannot widen what is permitted");
        }
    }
}

/// Bottom permits nothing, which is what makes *not granted* mean something.
///
/// It names the **capability**, not a field: there is no restriction for a field to have failed
/// against, and a refusal that named one would be describing a comparison nobody made.
#[test]
fn bottom_permits_nothing() {
    let e = permits(&decls(), None, &read_under("/data")).unwrap_err();
    assert_eq!(e, Reason::Capability("fs".into()));
}

/// A field nobody narrowed is top, so a grant that mentions the capability and not the field
/// permits every demand on it.
#[test]
fn an_unmentioned_field_is_top() {
    assert!(permits(&decls(), Some(&Restriction::new()), &read_under("/anything")).is_ok());
}

/// **The meet lands in canonical form at the grant level too.** A field met to its own default is
/// absence, one level down from normalize's rule for bounds -- otherwise `a & a != a` under the
/// type's own equality while every accessor still answers the same, which is an idempotence that
/// holds only as long as nobody looks.
#[test]
fn meeting_a_grant_with_itself_changes_nothing() {
    let d = decls();
    for g in [
        Grant::new().with_bare_cap("fs"),
        Grant::new().with_cap("fs", mount("/data")),
        Grant::new().with_cap("fs", mount("/data")).with_bound("tokens", Amount::Finite(5)),
        Grant::new(),
        // A field written explicitly AT ITS OWN TOP. Legal, and the case the first version of this
        // test never reached: the meet drops such a field from its output, so a grant carrying one
        // is not what meeting it with itself produces unless the input is canonical too.
        Grant::new().with_cap("fs", mount("/")),
        Grant::new().with_cap("fs", mount("/")).with_bound("tokens", Amount::Unbounded),
    ] {
        let g = g.normalize(&d);
        assert_eq!(g.meet(&g, &d), g, "meet is idempotent on a grant, not only on a shape");
    }

    // and normalizing is what makes that true, rather than the meet quietly agreeing with itself
    let written_at_top = Grant::new().with_cap("fs", mount("/"));
    assert_ne!(written_at_top.clone().normalize(&d), written_at_top, "a top field is absence");
    assert_eq!(written_at_top.normalize(&d), Grant::new().with_bare_cap("fs"));
}

/// A field carrying a value of the wrong shape is malformed: not narrower, not wider, not a grant.
/// The type cannot rule it out, so admission decides it.
#[test]
fn a_field_of_the_wrong_shape_is_malformed() {
    let d = decls();
    let bad = Grant::new()
        .with_cap("fs", BTreeMap::from([("mount".to_string(), Val::Amount(Amount::Finite(3)))]));
    assert_eq!(bad.malformed_field(&d), Some(("fs".to_string(), "mount".to_string())));

    let good = Grant::new().with_cap("fs", mount("/data"));
    assert_eq!(good.malformed_field(&d), None);
    // and a field nobody narrowed is not malformed, it is absent
    assert_eq!(Grant::new().with_bare_cap("fs").malformed_field(&d), None);
}

/// A demand naming a field the capability does not declare is refused. A grant cannot narrow what
/// nothing declares, so permitting it would be authority nobody could have withheld.
#[test]
fn a_demand_on_an_undeclared_field_is_refused() {
    let d = decls();
    let op = Operation {
        cap: "fs".into(),
        name: "read".into(),
        demands: BTreeMap::from([("nosuchfield".to_string(), Val::paths(["/".to_string()]))]),
    };
    let e = permits(&d, Some(&mount("/")), &op).unwrap_err();
    assert_eq!(e, Reason::Field("fs".into(), "nosuchfield".into()), "closed, not open");
}
